//! Runs one `{"op":…,"input":…}` case of the network side of the reference checks (shared
//! by the example that `scripts/verify-fuzz.mjs` drives and by the golden test): the polite
//! HTTP client, `lookup`, `verify_entries` on the recordings of
//! `packages/core/test/fixtures/refs`, and the pure helpers of `http.ts` and `lookup.ts`.
use overfull_bib::{BibEntry, parse_bib};
use overfull_refs::fetch::locale_compare;
use overfull_refs::http::{
    Clock, HttpClient, HttpGet, HttpSettings, ManualClock, RawResponse, Request, RequestOptions,
    TransportError, get_json, host_of, retry_after_ms,
};
use overfull_refs::lookup::{LookupError, lookup, pick_title_match, query_kind};
use overfull_refs::options::{LookupHint, MemoryCache, RefCache, RefsOptions, SearchOutcome};
use overfull_refs::replay::{Recordings, ReplayHttp};
use overfull_refs::verify::verify_entries;
use overfull_refs::{MaxAgeOption, RefsError, WorkRecord};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

const NOW: f64 = 1_800_000_000_000.0;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/core/test/fixtures/refs")
}

fn read_fixture(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).expect("fixture")
}

thread_local! {
    static RECORDINGS: Rc<Recordings> = {
        let main = read_fixture("http.json");
        let extra = read_fixture("http-sources.json");
        Rc::new(Recordings::from_json(&[&main, &extra]).expect("recordings"))
    };
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array().map(|a| {
        a.iter()
            .filter_map(|s| s.as_str().map(String::from))
            .collect()
    })
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

/// The options of a case, as the TypeScript tests pass them (plus the zero spacing and
/// delays of a replay).
fn options(v: &Value, replay: bool, cache: Option<&Rc<MemoryCache>>) -> RefsOptions {
    let mut o = RefsOptions {
        mailto: text(&v["mailto"]),
        openalex_key: text(&v["openalexKey"]),
        semantic_scholar_key: text(&v["semanticScholarKey"]),
        sources: strings(&v["sources"]),
        require_provenance: v["requireProvenance"].as_bool().unwrap_or(false),
        check_retractions: v["checkRetractions"].as_bool().unwrap_or(false),
        ignore: strings(&v["ignore"]).unwrap_or_default(),
        offline: v["offline"].as_bool().unwrap_or(false),
        refresh: v["refresh"].as_bool().unwrap_or(false),
        timeout_ms: v["timeoutMs"].as_u64(),
        title_budget_ms: v["titleBudgetMs"].as_f64(),
        arxiv_interval_ms: v["arxivIntervalMs"].as_f64(),
        crossref_interval_ms: v["crossrefIntervalMs"].as_f64(),
        dblp_sparql_interval_ms: v["dblpSparqlIntervalMs"].as_f64(),
        retry_delay_ms: v["retryDelayMs"].as_f64(),
        ..RefsOptions::default()
    };
    if replay {
        o.arxiv_interval_ms = Some(0.0);
        o.crossref_interval_ms = Some(0.0);
        o.retry_delay_ms = Some(0.0);
        o.dblp_sparql_interval_ms = Some(0.0);
    }
    o.cache_max_age_days = match &v["cacheMaxAgeDays"] {
        Value::Number(n) => Some(MaxAgeOption::Days(n.as_f64().unwrap_or(0.0))),
        Value::Object(m) => Some(MaxAgeOption::Partial {
            negative: m.get("negative").and_then(Value::as_f64),
            positive: m.get("positive").and_then(Value::as_f64),
        }),
        _ => None,
    };
    if let Some(h) = v.get("hint").filter(|h| h.is_object()) {
        o.hint = Some(LookupHint {
            author: text(&h["author"]),
            year: h["year"].as_f64(),
        });
    }
    if let Some(c) = cache {
        let c: Rc<dyn RefCache> = c.clone();
        o.cache = Some(c);
    }
    o
}

fn bib_entries(case: &Value) -> Vec<BibEntry> {
    let mut entries = parse_bib(&read_fixture(case["file"].as_str().expect("file")));
    if let Some(n) = case["limit"].as_u64() {
        entries.truncate(usize::try_from(n).unwrap_or(usize::MAX));
    }
    entries
}

fn clock() -> Rc<dyn Clock> {
    Rc::new(ManualClock::new(NOW))
}

#[allow(clippy::type_complexity)]
fn replay() -> (
    ReplayHttp,
    Rc<RefCell<Vec<String>>>,
    Rc<RefCell<Vec<String>>>,
) {
    let http = ReplayHttp::new(RECORDINGS.with(Rc::clone));
    let (calls, misses) = (http.calls.clone(), http.misses.clone());
    (http, calls, misses)
}

fn run_verify(case: &Value) -> Value {
    let entries = bib_entries(case);
    let input = &case["opts"];
    let cache = input["cache"]
        .as_bool()
        .unwrap_or(false)
        .then(|| Rc::new(MemoryCache::new()));
    let opts = options(input, true, cache.as_ref());
    let runs = case["runs"].as_u64().unwrap_or(1);
    let mut out = Vec::new();
    for _ in 0..runs {
        let (http, calls, misses) = replay();
        let results =
            verify_entries(&entries, &opts, Box::new(http), clock()).expect("not aborted");
        out.push(json!({
            "results": serde_json::to_value(&results).expect("json"),
            "calls": calls.borrow().clone(),
            "misses": misses.borrow().clone(),
        }));
    }
    let mut result = json!({ "runs": out });
    if let Some(c) = cache {
        result["cacheKeys"] = json!(c.keys());
    }
    result
}

fn entry_json(entry: &BibEntry) -> Value {
    let fields: Map<String, Value> = entry
        .fields
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    let order: Vec<&str> = entry.fields.iter().map(|(k, _)| k.as_str()).collect();
    json!({ "key": entry.key, "type": entry.kind, "fields": fields, "fieldOrder": order })
}

fn run_lookup(case: &Value) -> Value {
    let reported: Rc<RefCell<Option<SearchOutcome>>> = Rc::default();
    let mut opts = options(&case["opts"], true, None);
    let sink = reported.clone();
    opts.on_search = Some(Rc::new(move |o: &SearchOutcome| {
        *sink.borrow_mut() = Some(o.clone());
    }));
    let (http, calls, misses) = replay();
    let answer = lookup(
        case["query"].as_str().expect("query"),
        &opts,
        Box::new(http),
        clock(),
    );
    let outcome = match answer {
        Ok(None) => json!({"kind": "none"}),
        Ok(Some(r)) => json!({
            "kind": "found",
            "entry": entry_json(&r.entry),
            "source": r.source,
            "confidence": r.confidence,
        }),
        Err(LookupError::Ambiguous {
            message,
            candidates,
        }) => json!({
            "kind": "ambiguous",
            "message": message,
            "candidates": serde_json::to_value(candidates).expect("json"),
        }),
        Err(LookupError::Failed(message)) => json!({"kind": "error", "message": message}),
        Err(LookupError::Source(RefsError::Unavailable(e))) => {
            json!({"kind": "unavailable", "message": e.message})
        }
        Err(LookupError::Source(RefsError::Aborted)) => json!({"kind": "aborted"}),
    };
    let on_search = reported.borrow().as_ref().map(|o| {
        json!({
            "searched": o.searched,
            "failures": serde_json::to_value(&o.failures).expect("json"),
        })
    });
    json!({
        "outcome": outcome,
        "onSearch": on_search,
        "calls": calls.borrow().clone(),
        "misses": misses.borrow().clone(),
    })
}

// ---- the HTTP client on a script ----

struct Scripted {
    script: HashMap<String, Vec<Value>>,
    used: RefCell<HashMap<String, usize>>,
    calls: Rc<RefCell<Vec<String>>>,
}

impl HttpGet for Scripted {
    fn get(&self, req: &Request<'_>) -> Result<RawResponse, TransportError> {
        self.calls.borrow_mut().push(req.url.to_string());
        let host = host_of(req.url);
        let queue = self.script.get(&host).expect("a scripted host");
        let mut used = self.used.borrow_mut();
        let n = used.entry(host).or_insert(0);
        let step = &queue[(*n).min(queue.len() - 1)];
        *n += 1;
        if step["timeout"].as_bool().unwrap_or(false) {
            return Err(TransportError::Timeout { total: false });
        }
        if let Some(message) = step["error"].as_str() {
            return Err(TransportError::Network(message.to_string()));
        }
        Ok(RawResponse {
            status: u16::try_from(step["status"].as_u64().unwrap_or(200)).unwrap_or(200),
            body: step["body"].as_str().unwrap_or("").to_string(),
            content_type: step["contentType"].as_str().unwrap_or("").to_string(),
            retry_after: step["retryAfter"].as_str().map(String::from),
        })
    }
}

fn run_http(case: &Value) -> Value {
    let input = &case["opts"];
    let reported: Rc<RefCell<Vec<Value>>> = Rc::default();
    let sink = reported.clone();
    let settings = HttpSettings {
        timeout_ms: input["timeoutMs"].as_u64(),
        retry_delay_ms: input["retryDelayMs"].as_f64(),
        mailto: text(&input["mailto"]),
        semantic_scholar_key: input["semanticScholarKey"].as_bool().unwrap_or(false),
        arxiv_interval_ms: input["arxivIntervalMs"].as_f64(),
        crossref_interval_ms: input["crossrefIntervalMs"].as_f64(),
        dblp_sparql_interval_ms: input["dblpSparqlIntervalMs"].as_f64(),
        signal: None,
        on_unavailable: Some(Rc::new(move |host: &str, reason: &str| {
            sink.borrow_mut().push(json!([host, reason]));
        })),
    };
    let script: HashMap<String, Vec<Value>> = case["script"]
        .as_object()
        .expect("script")
        .iter()
        .map(|(h, q)| (h.clone(), q.as_array().cloned().unwrap_or_default()))
        .collect();
    let hosts: Vec<String> = {
        let mut h: Vec<String> = script.keys().cloned().collect();
        h.sort();
        h
    };
    let calls: Rc<RefCell<Vec<String>>> = Rc::default();
    let transport = Scripted {
        script,
        used: RefCell::default(),
        calls: calls.clone(),
    };
    let mut client = HttpClient::new(Box::new(transport), clock(), &settings);
    let mut steps = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        let url = step["url"].as_str().expect("url");
        let accept = step["accept"].as_str().unwrap_or("application/json");
        let headers: Vec<(String, String)> = step["headers"]
            .as_object()
            .map(|h| {
                h.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let request = RequestOptions {
            timeout_ms: step["timeoutMs"].as_u64(),
            best_effort: step["bestEffort"].as_bool().unwrap_or(false),
        };
        let answer = if step["json"].as_bool().unwrap_or(false) {
            get_json(&mut client, url, accept, &headers)
                .map(|(status, data)| json!({"status": status, "data": data}))
        } else {
            client
                .get(url, accept, &headers, request)
                .map(|r| json!({"status": r.status, "body": r.body, "contentType": r.content_type}))
        };
        steps.push(match answer {
            Ok(v) => json!({"ok": v}),
            Err(RefsError::Unavailable(e)) => {
                json!({"err": {"host": e.host, "message": e.message}})
            }
            Err(RefsError::Aborted) => json!({"aborted": true}),
        });
    }
    let down: Map<String, Value> = hosts
        .iter()
        .filter_map(|h| client.down_reason(h).map(|r| (h.clone(), json!(r))))
        .collect();
    json!({
        "steps": steps,
        "calls": calls.borrow().clone(),
        "unavailable": reported.borrow().clone(),
        "down": down,
    })
}

fn records(v: &Value) -> Vec<WorkRecord> {
    serde_json::from_value(v.clone()).expect("records")
}

fn run_pick(input: &Value) -> Value {
    let hint = input
        .get("hint")
        .filter(|h| h.is_object())
        .map(|h| LookupHint {
            author: text(&h["author"]),
            year: h["year"].as_f64(),
        });
    match pick_title_match(
        input["query"].as_str().expect("query"),
        &records(&input["records"]),
        hint.as_ref(),
    ) {
        None => Value::Null,
        Some(overfull_refs::lookup::TitlePick::Pick { record, confidence }) => {
            json!({"record": record, "confidence": confidence})
        }
        Some(overfull_refs::lookup::TitlePick::Ambiguous(found)) => json!({"ambiguous": found}),
    }
}

/// Runs one case.
pub fn run(case: &Value) -> Value {
    let input = &case["input"];
    match case["op"].as_str().expect("op") {
        "verify" => run_verify(input),
        "lookup" => run_lookup(input),
        "http" => run_http(input),
        "retry-after" => json!(retry_after_ms(
            input["header"].as_str(),
            input["fallback"].as_f64().expect("fallback"),
            input["now"].as_f64().expect("now"),
        )),
        "query-kind" => {
            let (kind, value) = query_kind(input["query"].as_str().expect("query"));
            json!({"kind": kind, "value": value})
        }
        "pick" => run_pick(input),
        "locale-compare" => json!(locale_compare(
            input["a"].as_str().expect("a"),
            input["b"].as_str().expect("b")
        ) as i32),
        other => panic!("unknown op {other}"),
    }
}
