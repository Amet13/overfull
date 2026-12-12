//! Reads one JSON array of arguments per line and prints the parse result as JSON, with the fixed
//! options `scripts/args-fuzz.mjs` gives Node's `parseArgs` (differential fuzzing).

use overfull_cli::args::{Opt, Value, parse_args};
use serde_json::{Map, json};
use std::io::BufRead;

fn main() {
    let options = [
        Opt::flag("help").short('h'),
        Opt::flag("json"),
        Opt::flag("all").short('a'),
        Opt::string("out").short('o'),
        Opt::string("base"),
        Opt::string("tag").multiple(),
        Opt::string("n").short('n'),
    ];
    for line in std::io::stdin().lock().lines() {
        let args: Vec<String> =
            serde_json::from_str(&line.expect("line")).expect("a JSON array of strings");
        let r = match parse_args(&args, &options) {
            Ok(p) => {
                let mut values = Map::new();
                for (k, v) in p.values {
                    values.insert(
                        k,
                        match v {
                            Value::Bool(b) => json!(b),
                            Value::Str(s) => json!(s),
                            Value::List(l) => json!(l),
                        },
                    );
                }
                json!({ "values": values, "positionals": p.positionals })
            }
            Err(e) => json!({ "error": e }),
        };
        println!("{r}");
    }
}
