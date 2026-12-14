//! `commands/cite.ts`: look a reference up and append a clean BibTeX entry to the bibliography.

use crate::args::{Opt, parse};
use crate::commands::backend::note_project;
use crate::config::{load_config, locate_project};
use crate::data;
use crate::io::{CliError, Io, json_out};
use crate::jspath::relative;
use crate::safety::inside_root_for_write;
use crate::text::js_trim;
use overfull_bib::{BibEntry, format_bib_entry, parse_bib};
use overfull_refs::http::{HttpGet, SystemClock, failure_reason};
use overfull_refs::{
    LookupError, LookupHint, LookupResult, RefsOptions, SearchOutcome, mark_cited, parse_doi,
    title_similarity, unescape_tex_id,
};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// What the lookup is run with: a query, the settings, the network. The tests give a fake one.
pub type LookupFn =
    dyn Fn(&str, &RefsOptions, Box<dyn HttpGet>) -> Result<Option<LookupResult>, LookupError>;

/// Core's source ids as shown to users.
fn source_label(id: &str) -> String {
    match id {
        "crossref" => "CrossRef",
        "doi.org" => "doi.org",
        "arxiv" => "arXiv",
        "dblp" => "dblp",
        "openalex" => "OpenAlex",
        "semanticscholar" => "Semantic Scholar",
        "acl" => "ACL Anthology",
        "europepmc" => "Europe PMC",
        other => other,
    }
    .to_string()
}

fn list(xs: &[String]) -> String {
    match xs {
        [] => String::new(),
        [one] => one.clone(),
        _ => format!("{} or {}", xs[..xs.len() - 1].join(", "), xs[xs.len() - 1]),
    }
}

fn is_safe_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '+' | '-' | '/')
}

/// A generated key reduced to the characters BibTeX, biber and `\cite` read as one token.
#[must_use]
pub fn sanitize_key(key: &str) -> String {
    let clean: String = key.chars().filter(|c| is_safe_key_char(*c)).collect();
    if clean.is_empty() {
        "anon".into()
    } else {
        clean
    }
}

fn unique_key(base: &str, taken: &std::collections::HashSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_string();
    }
    for suffix in 'b'..='z' {
        let k = format!("{base}{suffix}");
        if !taken.contains(&k) {
            return k;
        }
    }
    format!("{base}-{}", taken.len())
}

fn doi_of(e: &BibEntry) -> Option<String> {
    let d = e.get("doi").map(unescape_tex_id)?;
    if d.is_empty() {
        return None;
    }
    Some(parse_doi(&d).unwrap_or_else(|| d.to_lowercase()))
}

/// An existing entry for the same work: same DOI, same eprint, or same key and similar title.
fn find_existing<'a>(entries: &'a [BibEntry], entry: &BibEntry) -> Option<&'a BibEntry> {
    if let Some(doi) = doi_of(entry)
        && let Some(e) = entries.iter().find(|e| doi_of(e).as_deref() == Some(&doi))
    {
        return Some(e);
    }
    if let Some(arxiv) = entry.get("eprint").filter(|a| !a.is_empty()) {
        let arxiv = arxiv.to_lowercase();
        if let Some(e) = entries
            .iter()
            .find(|e| e.get("eprint").is_some_and(|x| x.to_lowercase() == arxiv))
        {
            return Some(e);
        }
    }
    let same = entries.iter().find(|e| e.key == entry.key)?;
    let sim = title_similarity(
        same.get("title").unwrap_or(""),
        entry.get("title").unwrap_or(""),
    );
    (sim >= 0.9).then_some(same)
}

/// JavaScript's `Number(text)` for the cases `--year` can tell apart.
fn js_number(text: &str) -> f64 {
    let t = js_trim(text);
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if t.len() > 2 && t[..2].eq_ignore_ascii_case(prefix) {
            return u64::from_str_radix(&t[2..], radix).map_or(f64::NAN, |n| {
                #[allow(clippy::cast_precision_loss)]
                let f = n as f64;
                f
            });
        }
    }
    let ok = t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'));
    if !ok {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// Today as `yyyy-mm-dd` (UTC), like `toISOString().slice(0, 10)`.
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    #[allow(clippy::cast_possible_wrap)]
    let days = (secs / 86_400) as i64;
    civil(days)
}

fn civil(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// A JSON number the way JavaScript prints it (`2017`, not `2017.0`).
fn js_num_value(n: f64) -> Value {
    #[allow(clippy::cast_possible_truncation)]
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

fn candidate_json(c: &overfull_refs::LookupCandidate) -> Value {
    let mut m = Map::new();
    m.insert("title".into(), c.title.clone().into());
    m.insert("authors".into(), c.authors.clone().into());
    if let Some(y) = c.year {
        m.insert("year".into(), js_num_value(y));
    }
    if let Some(v) = &c.venue {
        m.insert("venue".into(), v.clone().into());
    }
    if let Some(v) = &c.doi {
        m.insert("doi".into(), v.clone().into());
    }
    if let Some(v) = &c.arxiv_id {
        m.insert("arxivId".into(), v.clone().into());
    }
    m.insert("source".into(), c.source.clone().into());
    Value::Object(m)
}

fn failures_json(f: &[(String, String)]) -> Value {
    Value::Array(
        f.iter()
            .map(|(s, r)| {
                let mut m = Map::new();
                m.insert("source".into(), s.clone().into());
                m.insert("reason".into(), r.clone().into());
                Value::Object(m)
            })
            .collect(),
    )
}

/// The real lookup.
pub fn real_lookup(
    query: &str,
    opts: &RefsOptions,
    transport: Box<dyn HttpGet>,
) -> Result<Option<LookupResult>, LookupError> {
    overfull_refs::lookup(query, opts, transport, Rc::new(SystemClock))
}

/// `overfull cite` with the real network.
pub fn cite_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    let transport = crate::test_hooks::refs_transport(io)?;
    cite_with(args, io, &real_lookup, move || transport)
}

#[allow(clippy::too_many_lines)]
pub fn cite_with(
    args: &[String],
    io: &Io,
    lookup: &LookupFn,
    transport: impl FnOnce() -> Box<dyn HttpGet>,
) -> Result<i32, CliError> {
    let p = parse(
        args,
        &[
            Opt::string("bib"),
            Opt::string("key"),
            Opt::string("author"),
            Opt::string("year"),
            Opt::flag("dry-run"),
            Opt::flag("json"),
            Opt::string("mailto"),
            Opt::string("config"),
        ],
        "cite",
    )?;
    if p.flag("help") {
        io.out(data::cli().help("cite").unwrap_or_default());
        return Ok(0);
    }
    let json = p.flag("json");
    let query = js_trim(&p.positionals.join(" ")).to_string();
    if query.is_empty() {
        return Err(CliError::Usage(
            "Give a DOI, arXiv id, ACL Anthology id, PMID or title: `overfull cite 10.1145/359545.359563`"
                .into(),
        ));
    }
    let explicit_key = p.str("key").filter(|k| !k.is_empty());
    if let Some(k) = p.str("key")
        && (k.is_empty() || !k.chars().all(is_safe_key_char))
    {
        return Err(CliError::Usage(format!(
            "Invalid --key \"{k}\": use only letters, digits and _ : . + - / (a BibTeX key cannot contain spaces, braces, commas or quotes)."
        )));
    }
    let location = locate_project(&io.cwd, p.str("config"));
    note_project(io, &location);
    let config = load_config(&location.root, p.str("config"), &io.env, None)?;
    let bib_arg = p.str("bib").filter(|b| !b.is_empty());
    let bib_in_root = bib_arg.map_or_else(
        || {
            config
                .bib
                .first()
                .cloned()
                .unwrap_or_else(|| "references.bib".into())
        },
        |b| location.rebase(b),
    );
    let bib_path = inside_root_for_write(&config.root, &bib_in_root, "Bibliography file")?;
    let bib_rel = if location.above.is_some() {
        relative(&io.cwd, &bib_path).replace('\\', "/")
    } else {
        bib_in_root.clone()
    };
    let text = match std::fs::read(&bib_path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(CliError::Internal(e.to_string())),
    };
    let entries = parse_bib(&text);

    let env = |k: &str| io.env.get(k).filter(|v| !v.is_empty()).cloned();
    let mailto = p
        .str("mailto")
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .or_else(|| config.references.mailto.clone());
    let author = p.str("author").filter(|a| !a.is_empty());
    let year_text = p.str("year");
    let year = year_text.map(js_number);
    if let (Some(y), Some(t)) = (year, year_text)
        && !(y.fract() == 0.0 && y > 1000.0 && y < 3000.0)
    {
        return Err(CliError::Usage(format!(
            "--year must be a four-digit year, got `{t}`"
        )));
    }
    let hint = (author.is_some() || year.is_some()).then(|| LookupHint {
        author: author.map(str::to_string),
        year,
    });
    let outcome: Rc<RefCell<Option<SearchOutcome>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&outcome);
    let mut opts = RefsOptions {
        mailto,
        openalex_key: env("OPENALEX_API_KEY"),
        semantic_scholar_key: env("SEMANTIC_SCHOLAR_API_KEY"),
        hint,
        on_search: Some(Rc::new(move |o: &SearchOutcome| {
            *sink.borrow_mut() = Some(o.clone());
        })),
        ..RefsOptions::default()
    };
    crate::test_hooks::refs_timing(io, &mut opts);
    let tracked = || {
        let o = outcome.borrow().clone().unwrap_or_default();
        let searched: Vec<String> = o.searched.iter().map(|s| source_label(s)).collect();
        let failures: Vec<(String, String)> = o
            .failures
            .iter()
            .map(|f| (source_label(&f.source), f.reason.clone()))
            .collect();
        (searched, failures)
    };
    let not_found = |message: &str, searched: &[String], failures: &[(String, String)]| {
        if json {
            let mut m = Map::new();
            m.insert("found".into(), false.into());
            m.insert("query".into(), query.clone().into());
            m.insert("searched".into(), searched.to_vec().into());
            m.insert("failures".into(), failures_json(failures));
            m.insert("message".into(), message.to_string().into());
            io.out(&json_out(m));
        } else {
            io.err(&format!("{message}\n"));
        }
        Ok(1)
    };
    let unreachable = |failures: &[(String, String)]| {
        let names: Vec<String> = failures.iter().map(|f| f.0.clone()).collect();
        format!(
            "Could not reach {}: {}. Check your network or give a DOI/arXiv id later. Nothing was added.",
            list(&names),
            failures
                .iter()
                .map(|f| format!("{}: {}", f.0, f.1))
                .collect::<Vec<_>>()
                .join("; ")
        )
    };
    let found = match lookup(&query, &opts, transport()) {
        Ok(f) => f,
        Err(LookupError::Ambiguous {
            message,
            candidates,
        }) => {
            if json {
                let mut m = Map::new();
                m.insert("ambiguous".into(), true.into());
                m.insert("message".into(), message.into());
                m.insert(
                    "candidates".into(),
                    Value::Array(candidates.iter().map(candidate_json).collect()),
                );
                io.out(&json_out(m));
            } else {
                let lines: Vec<String> = candidates
                    .iter()
                    .map(|c| {
                        let who = match c.authors.first() {
                            Some(a) if c.authors.len() > 1 => format!("{a} et al."),
                            Some(a) => a.clone(),
                            None => "unknown author".into(),
                        };
                        let id = if let Some(d) = c.doi.as_deref().filter(|d| !d.is_empty()) {
                            format!("doi {d}")
                        } else if let Some(a) = c.arxiv_id.as_deref().filter(|a| !a.is_empty()) {
                            format!("arXiv:{a}")
                        } else {
                            format!("{}, no DOI", c.source)
                        };
                        let year = c
                            .year
                            .filter(|y| *y != 0.0)
                            .map_or(String::new(), |y| format!(", {}", js_year(y)));
                        let venue = c
                            .venue
                            .as_deref()
                            .filter(|v| !v.is_empty())
                            .map_or(String::new(), |v| format!(", {v}"));
                        format!("  - {} ({who}{year}{venue}) — {id}", c.title)
                    })
                    .collect();
                io.err(&format!(
                    "{message} Nothing was added.\n{}\nCite the right one by DOI (`overfull cite <doi>`), or rerun with --author/--year. If none is right, ask the author.\n",
                    lines.join("\n")
                ));
            }
            return Ok(1);
        }
        Err(e) => {
            let (searched, mut failures) = tracked();
            if failures.is_empty() {
                let reason = match &e {
                    LookupError::Failed(m) => m.clone(),
                    LookupError::Source(s) => failure_reason(s),
                    LookupError::Ambiguous { message, .. } => message.clone(),
                };
                failures = vec![("lookup".into(), reason)];
            }
            return not_found(&unreachable(&failures), &searched, &failures);
        }
    };
    let Some(found) = found else {
        let (searched, failures) = tracked();
        if searched.is_empty() && !failures.is_empty() {
            return not_found(&unreachable(&failures), &searched, &failures);
        }
        let where_ = if searched.is_empty() {
            String::new()
        } else {
            format!(" in {}", list(&searched))
        };
        let down = if failures.is_empty() {
            String::new()
        } else {
            let names: Vec<String> = failures.iter().map(|f| f.0.clone()).collect();
            format!(
                " ({} could not be reached: {})",
                list(&names),
                failures
                    .iter()
                    .map(|f| f.1.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        };
        return not_found(
            &format!(
                "No confident match for \"{query}\"{where_}{down}. Nothing was added.\nAsk the author for the DOI or arXiv id (or the exact title), then run `overfull cite` again. Do not write the entry by hand from memory."
            ),
            &searched,
            &failures,
        );
    };
    let mut entry = found.entry.clone();
    entry.key = match explicit_key {
        Some(k) => k.to_string(),
        None => sanitize_key(&entry.key),
    };
    let emit = |key: &str, entry_text: &str, added: bool, message: &str| {
        if json {
            let mut m = Map::new();
            m.insert("key".into(), key.to_string().into());
            m.insert("entry".into(), entry_text.to_string().into());
            m.insert("source".into(), found.source.clone().into());
            m.insert("confidence".into(), js_num_value(found.confidence));
            m.insert("added".into(), added.into());
            m.insert("bib".into(), bib_rel.clone().into());
            io.out(&json_out(m));
        } else {
            io.out(&format!("{message}\n{key}\n"));
        }
    };
    if let Some(existing) = find_existing(&entries, &entry) {
        emit(
            &existing.key,
            &existing.raw,
            false,
            &format!("Already in {bib_rel} as `{}`; nothing added.", existing.key),
        );
        return Ok(0);
    }
    let taken: std::collections::HashSet<String> = entries.iter().map(|e| e.key.clone()).collect();
    if let Some(k) = explicit_key
        && taken.contains(k)
    {
        return Err(CliError::Usage(format!(
            "Key `{k}` is already used in {bib_rel} by a different entry. Choose another --key."
        )));
    }
    entry.key = unique_key(&entry.key, &taken);
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let formatted = normalize_eol(
        &format_bib_entry(&mark_cited(&entry, &found.source, &today())),
        eol,
    );
    let where_ = format!(
        "from {} (confidence {})",
        found.source,
        to_fixed2(found.confidence)
    );
    if p.flag("dry-run") {
        emit(
            &entry.key,
            &formatted,
            false,
            &format!("{formatted}\nDry run: not written to {bib_rel}. Match {where_}."),
        );
        return Ok(0);
    }
    let sep = if text.is_empty() || ends_with_blank_line(&text) {
        ""
    } else if text.ends_with('\n') {
        eol
    } else {
        // Two line breaks, the file's own kind.
        if eol == "\r\n" { "\r\n\r\n" } else { "\n\n" }
    };
    std::fs::write(&bib_path, format!("{text}{sep}{formatted}"))
        .map_err(|e| CliError::Internal(e.to_string()))?;
    emit(
        &entry.key,
        &formatted,
        true,
        &format!(
            "Added `{}` to {bib_rel} {where_}. Cite it with \\cite{{{}}}.",
            entry.key, entry.key
        ),
    );
    Ok(0)
}

fn js_year(y: f64) -> String {
    #[allow(clippy::cast_possible_truncation)]
    if y.fract() == 0.0 {
        (y as i64).to_string()
    } else {
        y.to_string()
    }
}

/// `toFixed(2)`: ties of the exact decimal value round up (Rust rounds them to even).
#[allow(clippy::float_cmp)]
fn to_fixed2(c: f64) -> String {
    let tie = (c * 8.0).fract() == 0.0 && (c * 1000.0) % 10.0 == 5.0;
    if tie {
        format!("{:.2}", c + 1e-9)
    } else {
        format!("{c:.2}")
    }
}

fn normalize_eol(s: &str, eol: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' && chars.peek() == Some(&'\n') {
            chars.next();
            out.push_str(eol);
        } else if c == '\n' {
            out.push_str(eol);
        } else {
            out.push(c);
        }
    }
    out
}

/// `/(\r?\n){2}$/`.
fn ends_with_blank_line(t: &str) -> bool {
    let Some(t) = t.strip_suffix('\n') else {
        return false;
    };
    let t = t.strip_suffix('\r').unwrap_or(t);
    t.ends_with('\n')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(20_801), "2026-12-14");
    }

    #[test]
    fn keys() {
        assert_eq!(sanitize_key("a b{c}"), "abc");
        assert_eq!(sanitize_key("{}"), "anon");
    }

    #[test]
    fn numbers() {
        assert!((js_number(" 2020 ") - 2020.0).abs() < f64::EPSILON);
        assert!((js_number("") - 0.0).abs() < f64::EPSILON);
        assert!((js_number("0x7e4") - 2020.0).abs() < f64::EPSILON);
        assert!(js_number("2020a").is_nan());
        assert!(js_number("inf").is_nan());
    }

    #[test]
    fn blank_endings() {
        assert!(ends_with_blank_line("a\n\n"));
        assert!(ends_with_blank_line("a\r\n\r\n"));
        assert!(!ends_with_blank_line("a\n"));
        assert!(!ends_with_blank_line("a"));
    }

    use std::path::PathBuf;

    struct NoNet;
    impl HttpGet for NoNet {
        fn get(
            &self,
            _: &overfull_refs::http::Request<'_>,
        ) -> Result<overfull_refs::http::RawResponse, overfull_refs::http::TransportError> {
            Err(overfull_refs::http::TransportError::Network(
                "offline".into(),
            ))
        }
    }

    fn project(bib: Option<&str>) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "overfull-cite-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n").unwrap();
        if let Some(b) = bib {
            std::fs::write(dir.join("references.bib"), b).unwrap();
        }
        dir
    }

    fn vaswani() -> LookupResult {
        let e = parse_bib(
            "@inproceedings{vaswani2017attention,\n  author = {Vaswani, Ashish},\n  title = {Attention is All you Need},\n  year = {2017},\n  doi = {10.48550/arXiv.1706.03762}\n}\n",
        )
        .remove(0);
        LookupResult {
            entry: e,
            source: "crossref".into(),
            confidence: 0.98,
        }
    }

    fn run(
        dir: &std::path::Path,
        args: &[&str],
        result: Result<Option<LookupResult>, LookupError>,
    ) -> (Result<i32, CliError>, String, String) {
        let (mut io, out, err) = Io::capture(&[]);
        io.cwd = dir.to_string_lossy().into_owned();
        let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
        let lookup = move |_: &str, _: &RefsOptions, _: Box<dyn HttpGet>| result.clone();
        let code = cite_with(&args, &io, &lookup, || Box::new(NoNet));
        let (o, e) = (out.borrow().clone(), err.borrow().clone());
        (code, o, e)
    }

    #[test]
    fn appends_an_entry_and_prints_the_key_last() {
        let dir = project(Some("@book{a,\n  title = {A}\n}\n"));
        let (code, out, _) = run(&dir, &["x"], Ok(Some(vaswani())));
        assert_eq!(code.unwrap(), 0);
        assert!(out.starts_with(
            "Added `vaswani2017attention` to references.bib from crossref (confidence 0.98)."
        ));
        assert!(out.ends_with("\nvaswani2017attention\n"));
        let bib = std::fs::read_to_string(dir.join("references.bib")).unwrap();
        assert!(
            bib.starts_with("@book{a,\n  title = {A}\n}\n\n@inproceedings{vaswani2017attention,")
        );
        assert!(bib.contains("x-overfull"));
        // The same work again: nothing is added.
        let (code, out, _) = run(&dir, &["x"], Ok(Some(vaswani())));
        assert_eq!(code.unwrap(), 0);
        assert!(
            out.starts_with("Already in references.bib as `vaswani2017attention`; nothing added.")
        );
    }

    #[test]
    fn dry_run_and_explicit_key() {
        let dir = project(None);
        let (code, out, _) = run(
            &dir,
            &["x", "--key", "attn", "--dry-run", "--json"],
            Ok(Some(vaswani())),
        );
        assert_eq!(code.unwrap(), 0);
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["key"], "attn");
        assert_eq!(v["added"], false);
        assert_eq!(v["confidence"], 0.98);
        assert!(!dir.join("references.bib").exists());
    }

    #[test]
    fn refuses_a_bad_key_a_taken_key_and_a_bad_year() {
        let dir = project(Some("@book{taken,\n  title = {Other}\n}\n"));
        let (code, _, _) = run(&dir, &["x", "--key", "a b"], Ok(Some(vaswani())));
        assert!(matches!(code, Err(CliError::Usage(m)) if m.starts_with("Invalid --key \"a b\"")));
        let (code, _, _) = run(&dir, &["x", "--key", "taken"], Ok(Some(vaswani())));
        assert!(
            matches!(code, Err(CliError::Usage(m)) if m.contains("already used in references.bib"))
        );
        let (code, _, _) = run(&dir, &["x", "--year", "17"], Ok(Some(vaswani())));
        assert!(
            matches!(code, Err(CliError::Usage(m)) if m == "--year must be a four-digit year, got `17`")
        );
        let (code, _, _) = run(&dir, &[], Ok(None));
        assert!(matches!(code, Err(CliError::Usage(_))));
    }

    #[test]
    fn no_match_and_ambiguous_exit_1() {
        let dir = project(None);
        let (code, out, err) = run(&dir, &["x", "--json"], Ok(None));
        assert_eq!(code.unwrap(), 1);
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["found"], false);
        assert_eq!(err.len(), 0);
        let (code, _, err) = run(&dir, &["Deep learning"], Ok(None));
        assert_eq!(code.unwrap(), 1);
        assert!(err.starts_with("No confident match for \"Deep learning\". Nothing was added."));
        let ambiguous = LookupError::Ambiguous {
            message: "Several works match.".into(),
            candidates: vec![overfull_refs::LookupCandidate {
                title: "Deep learning".into(),
                authors: vec!["Yann LeCun".into(), "Y Bengio".into()],
                year: Some(2015.0),
                venue: Some("Nature".into()),
                doi: Some("10.1038/nature14539".into()),
                arxiv_id: None,
                source: "crossref".into(),
            }],
        };
        let (code, _, err) = run(&dir, &["Deep learning"], Err(ambiguous));
        assert_eq!(code.unwrap(), 1);
        assert!(err.contains(
            "  - Deep learning (Yann LeCun et al., 2015, Nature) — doi 10.1038/nature14539"
        ));
    }

    #[test]
    fn fixed2_rounds_ties_up() {
        assert_eq!(to_fixed2(0.125), "0.13");
        assert_eq!(to_fixed2(0.98), "0.98");
        assert_eq!(to_fixed2(1.0), "1.00");
    }
}
