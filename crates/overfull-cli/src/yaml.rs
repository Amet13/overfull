//! YAML text to a JSON value, with the values the `yaml` npm package gives JavaScript: YAML 1.2
//! core schema, numbers as doubles, mapping keys as strings (integer-like keys first, as in a
//! JavaScript object), duplicate keys and several documents as errors.
//!
//! The error text is the Rust parser's, not the npm package's; callers only compare that it is
//! an error.

use overfull_venue::Year;
use saphyr::{LoadableYamlNode, Scalar, Yaml};
use serde_json::{Map, Number, Value};

/// A JavaScript number as a JSON number: whole values print without a fraction.
#[must_use]
pub fn js_number(f: f64) -> Value {
    if f.is_finite() && f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_992.0 {
        // Exact: the value is whole and within 2^53.
        #[allow(clippy::cast_possible_truncation)]
        return Value::Number(Number::from(f as i64));
    }
    Number::from_f64(f).map_or(Value::Null, Value::Number)
}

/// `String(number)`.
#[must_use]
pub fn js_number_string(n: &Number) -> String {
    Year::Number(n.clone()).display()
}

/// `String(value)`: what JavaScript's string conversion makes of a parsed value.
#[must_use]
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => js_number_string(n),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    js_string(x)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn key_string(k: &Yaml) -> Result<String, String> {
    let v = convert(k)?;
    Ok(match &v {
        Value::Null => String::new(),
        Value::Array(_) | Value::Object(_) => v.to_string(),
        _ => js_string(&v),
    })
}

/// True for the keys JavaScript lists first, in numeric order: canonical array indexes.
fn array_index(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok()?;
    (n != u32::MAX && n.to_string() == k).then_some(n)
}

fn convert(y: &Yaml) -> Result<Value, String> {
    match y {
        Yaml::Value(s) => Ok(match s {
            Scalar::Null => Value::Null,
            Scalar::Boolean(b) => Value::Bool(*b),
            #[allow(clippy::cast_precision_loss)]
            Scalar::Integer(i) => js_number(*i as f64),
            Scalar::FloatingPoint(f) => js_number(f.0),
            Scalar::String(s) => Value::String(s.to_string()),
        }),
        Yaml::Sequence(items) => items
            .iter()
            .map(convert)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Yaml::Mapping(map) => {
            let mut entries: Vec<(String, Value)> = Vec::new();
            for (k, v) in map {
                let key = key_string(k)?;
                let value = convert(v)?;
                if let Some(slot) = entries.iter_mut().find(|(e, _)| *e == key) {
                    slot.1 = value;
                } else {
                    entries.push((key, value));
                }
            }
            let (mut idx, rest): (Vec<_>, Vec<_>) = entries
                .into_iter()
                .partition(|(k, _)| array_index(k).is_some());
            idx.sort_by_key(|(k, _)| array_index(k));
            let mut out = Map::new();
            for (k, v) in idx.into_iter().chain(rest) {
                out.insert(k, v);
            }
            Ok(Value::Object(out))
        }
        Yaml::Tagged(_, node) => convert(node),
        _ => Err("unsupported YAML node".into()),
    }
}

/// YAML forbids a tab in a line's indentation; the `yaml` package says so, the Rust parser does
/// not. Block scalar bodies (after `|` or `>`) may contain tabs.
fn tab_indentation(text: &str) -> bool {
    let mut block: Option<usize> = None;
    for line in text.split('\n') {
        let body = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - body.len();
        if body.is_empty() || body.starts_with('\r') {
            continue;
        }
        if let Some(n) = block {
            if indent > n {
                continue;
            }
            block = None;
        }
        if line[..indent].contains('\t') && !body.starts_with('#') {
            return true;
        }
        let code = body.split(" #").next().unwrap_or(body).trim_end();
        let header = code.rsplit([' ', ':', '-']).next().unwrap_or("");
        if header.starts_with(['|', '>'])
            && header[1..]
                .chars()
                .all(|c| matches!(c, '+' | '-' | '0'..='9'))
        {
            block = Some(indent);
        }
    }
    false
}

/// Parses one YAML document. Empty text is `null`.
///
/// # Errors
/// When the text is not valid YAML, has duplicate keys, or holds several documents.
pub fn parse_yaml(text: &str) -> Result<Value, String> {
    if tab_indentation(text) {
        return Err("Tabs are not allowed as indentation".into());
    }
    let docs = Yaml::load_from_str(text).map_err(|e| e.to_string())?;
    match docs.len() {
        0 => Ok(Value::Null),
        1 => convert(&docs[0]),
        _ => Err("Source contains multiple documents. Please use YAML.parseAllDocuments()".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalars_and_keys() {
        let v = parse_yaml("b: 1\n2: x\na: [true, ~, 1.5, 0x10, 'q']\n1: y").expect("valid");
        assert_eq!(
            v.to_string(),
            r#"{"1":"y","2":"x","b":1,"a":[true,null,1.5,16,"q"]}"#
        );
        assert!(parse_yaml("a: 1\na: 2").is_err());
        assert!(parse_yaml("a: [").is_err());
        assert!(parse_yaml("\tmain: a").is_err());
        assert!(parse_yaml("a:\n\tb: 1").is_err());
        assert!(parse_yaml("a: |\n  x\ty\n  \tz\nb: 1").is_ok());
        assert!(parse_yaml("a:\tb").is_ok());
        assert_eq!(parse_yaml("").expect("empty"), Value::Null);
    }
}
