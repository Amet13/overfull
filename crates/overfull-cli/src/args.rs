//! `args.ts`: Node's strict `util.parseArgs` (with `allowPositionals`), reproduced token by token
//! so the usage error messages match, plus the `str`/`list`/`int` helpers.

use crate::io::CliError;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Str,
}

#[derive(Debug, Clone)]
pub struct Opt {
    pub name: &'static str,
    pub kind: Kind,
    pub short: Option<char>,
    pub multiple: bool,
}

impl Opt {
    #[must_use]
    pub const fn flag(name: &'static str) -> Opt {
        Opt {
            name,
            kind: Kind::Bool,
            short: None,
            multiple: false,
        }
    }

    #[must_use]
    pub const fn string(name: &'static str) -> Opt {
        Opt {
            name,
            kind: Kind::Str,
            short: None,
            multiple: false,
        }
    }

    #[must_use]
    pub const fn short(self, c: char) -> Opt {
        Opt {
            short: Some(c),
            ..self
        }
    }

    #[must_use]
    pub const fn multiple(self) -> Opt {
        Opt {
            multiple: true,
            ..self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Str(String),
    List(Vec<String>),
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub values: HashMap<String, Value>,
    pub positionals: Vec<String>,
}

impl Parsed {
    #[must_use]
    pub fn flag(&self, name: &str) -> bool {
        matches!(self.values.get(name), Some(Value::Bool(true)))
    }

    /// The last string given for `name`.
    #[must_use]
    pub fn str(&self, name: &str) -> Option<&str> {
        match self.values.get(name) {
            Some(Value::Str(s)) => Some(s),
            Some(Value::List(l)) => l.last().map(String::as_str),
            _ => None,
        }
    }
}

struct Token {
    name: String,
    raw_name: String,
    value: Option<String>,
    inline: bool,
}

fn find_name(options: &[Opt], short: char) -> String {
    options
        .iter()
        .find(|o| o.short == Some(short))
        .map_or_else(|| short.to_string(), |o| o.name.to_string())
}

fn spec<'a>(options: &'a [Opt], name: &str) -> Option<&'a Opt> {
    options.iter().find(|o| o.name == name)
}

fn is_str(options: &[Opt], name: &str) -> bool {
    spec(options, name).is_some_and(|o| o.kind == Kind::Str)
}

fn unknown(raw: &str) -> String {
    format!("Unknown option '{raw}'")
}

fn check(options: &[Opt], t: &Token) -> Result<(), String> {
    let Some(o) = spec(options, &t.name) else {
        return Err(unknown(&t.raw_name));
    };
    let both = o.short.map_or_else(
        || format!("--{}", o.name),
        |s| format!("-{s}, --{}", o.name),
    );
    match o.kind {
        Kind::Str if t.value.is_none() => Err(format!("Option '{both} <value>' argument missing")),
        Kind::Bool if t.value.is_some() => {
            Err(format!("Option '{both}' does not take an argument"))
        }
        _ => Ok(()),
    }?;
    if !t.inline
        && t.value
            .as_ref()
            .is_some_and(|v| v.chars().count() > 1 && v.starts_with('-'))
    {
        let example = if t.raw_name.starts_with("--") {
            format!("'{}=-XYZ'", t.raw_name)
        } else {
            format!("'--{}=-XYZ' or '{}-XYZ'", t.name, t.raw_name)
        };
        return Err(format!(
            "Option '{r}' argument is ambiguous.\nDid you forget to specify the option argument for '{r}'?\nTo specify an option argument starting with a dash use {example}.",
            r = t.raw_name
        ));
    }
    Ok(())
}

/// Node's strict `parseArgs`; the error is Node's message up to ". To specify".
pub fn parse_args(args: &[String], options: &[Opt]) -> Result<Parsed, String> {
    let mut rem: VecDeque<String> = args.iter().cloned().collect();
    let mut out = Parsed::default();
    while let Some(arg) = rem.pop_front() {
        let chars: Vec<char> = arg.chars().collect();
        if arg == "--" {
            out.positionals.extend(rem.drain(..));
            break;
        }
        let tok = if chars.len() == 2 && chars[0] == '-' && chars[1] != '-' {
            // A lone short option, `-f`, taking the next argument when it is a string option.
            let name = find_name(options, chars[1]);
            let value = if is_str(options, &name) {
                rem.pop_front()
            } else {
                None
            };
            Some(Token {
                name,
                raw_name: arg.clone(),
                value,
                inline: false,
            })
        } else if chars.len() > 2 && chars[0] == '-' && chars[1] != '-' {
            let name = find_name(options, chars[1]);
            if is_str(options, &name) {
                // `-fFILE`
                Some(Token {
                    name,
                    raw_name: format!("-{}", chars[1]),
                    value: Some(chars[2..].iter().collect()),
                    inline: true,
                })
            } else {
                // `-fXzy` is `-f -X -z -y`; a string option in the middle takes the rest.
                let mut expanded = Vec::new();
                for (i, &c) in chars.iter().enumerate().skip(1) {
                    let n = find_name(options, c);
                    if !is_str(options, &n) || i == chars.len() - 1 {
                        expanded.push(format!("-{c}"));
                    } else {
                        let rest: String = chars[i + 1..].iter().collect();
                        expanded.push(format!("-{c}{rest}"));
                        break;
                    }
                }
                for e in expanded.into_iter().rev() {
                    rem.push_front(e);
                }
                None
            }
        } else if chars.len() > 2 && arg.starts_with("--") {
            // `--name` or `--name=value` (an `=` at index 2 does not count).
            if let Some(eq) = chars.iter().skip(3).position(|&c| c == '=').map(|p| p + 3) {
                Some(Token {
                    name: chars[2..eq].iter().collect(),
                    raw_name: chars[..eq].iter().collect(),
                    value: Some(chars[eq + 1..].iter().collect()),
                    inline: true,
                })
            } else {
                let name: String = chars[2..].iter().collect();
                let value = if is_str(options, &name) {
                    rem.pop_front()
                } else {
                    None
                };
                Some(Token {
                    name,
                    raw_name: arg.clone(),
                    value,
                    inline: false,
                })
            }
        } else {
            out.positionals.push(arg);
            continue;
        };
        let Some(t) = tok else { continue };
        check(options, &t)?;
        let o = spec(options, &t.name).expect("checked");
        let v = match (o.kind, t.value) {
            (Kind::Bool, _) => Value::Bool(true),
            (Kind::Str, v) => {
                let v = v.unwrap_or_default();
                if o.multiple {
                    let mut list = match out.values.remove(&t.name) {
                        Some(Value::List(l)) => l,
                        _ => Vec::new(),
                    };
                    list.push(v);
                    Value::List(list)
                } else {
                    Value::Str(v)
                }
            }
        };
        out.values.insert(t.name, v);
    }
    Ok(out)
}

/// Strict parseArgs with `--help`/`-h`, turning errors into a usage error.
pub fn parse(args: &[String], options: &[Opt], command: &str) -> Result<Parsed, CliError> {
    let mut all = vec![Opt::flag("help").short('h')];
    all.extend_from_slice(options);
    parse_args(args, &all).map_err(|msg| {
        CliError::Usage(format!("{msg}\nRun `overfull {command} --help` for usage."))
    })
}

/// A comma-separated option as a list of trimmed, non-empty items.
#[must_use]
pub fn list(v: Option<&str>) -> Option<Vec<String>> {
    v.map(|s| {
        s.split(',')
            .map(|x| crate::text::js_trim(x).to_string())
            .filter(|x| !x.is_empty())
            .collect()
    })
}

/// A positive integer option (JavaScript `Number(s)` rules for the plain decimal cases).
pub fn int(v: Option<&str>, name: &str) -> Result<Option<i64>, CliError> {
    let Some(s) = v else { return Ok(None) };
    let t = crate::text::js_trim(s);
    let n = if t.is_empty() {
        Some(0.0)
    } else {
        t.parse::<f64>()
            .ok()
            .filter(|_| !t.contains(['i', 'I', 'n', 'N']))
    };
    match n {
        Some(n) if n.fract() == 0.0 && n > 0.0 && n < 9.0e15 => Ok(Some(n as i64)),
        _ => Err(CliError::Usage(format!(
            "--{name} must be a positive integer, got \"{s}\""
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Parsed, String> {
        let a: Vec<String> = args.iter().map(ToString::to_string).collect();
        parse_args(
            &a,
            &[
                Opt::flag("help").short('h'),
                Opt::flag("json"),
                Opt::string("out").short('o'),
                Opt::string("tag").multiple(),
            ],
        )
    }

    #[test]
    fn values_and_positionals() {
        let p = run(&[
            "a", "--json", "-ofile", "--tag=x", "--tag", "y", "--", "--z",
        ])
        .unwrap();
        assert!(p.flag("json"));
        assert_eq!(p.str("out"), Some("file"));
        assert_eq!(p.values["tag"], Value::List(vec!["x".into(), "y".into()]));
        assert_eq!(p.positionals, ["a", "--z"]);
    }

    #[test]
    fn errors_match_node() {
        assert_eq!(run(&["--foo"]).unwrap_err(), "Unknown option '--foo'");
        assert_eq!(
            run(&["-o"]).unwrap_err(),
            "Option '-o, --out <value>' argument missing"
        );
        assert_eq!(
            run(&["--json=1"]).unwrap_err(),
            "Option '--json' does not take an argument"
        );
        assert_eq!(run(&["-h=1"]).unwrap_err(), "Unknown option '-='");
        assert!(
            run(&["--out", "-x"])
                .unwrap_err()
                .starts_with("Option '--out' argument is ambiguous.")
        );
    }

    #[test]
    fn int_rules() {
        assert_eq!(int(Some("3"), "n").unwrap(), Some(3));
        assert!(int(Some("0"), "n").is_err());
        assert!(int(Some("1.5"), "n").is_err());
        assert!(int(Some(""), "n").is_err());
    }
}
