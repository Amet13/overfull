//! The generated table (`data/cli.json`, written by `scripts/build-cli-data.mjs`): version, help
//! texts and rules, until each piece is ported.

use serde_json::{Map, Value};
use std::sync::OnceLock;

#[derive(Debug)]
pub struct CliData {
    pub version: String,
    /// The main help with `{version}` where the version goes.
    pub main_help: String,
    /// Command name to help text, in contract order.
    pub commands: Vec<(String, String)>,
    /// Every rule as the TypeScript registry lists it (key order kept).
    pub rules: Vec<Map<String, Value>>,
}

static DATA: OnceLock<CliData> = OnceLock::new();

#[must_use]
pub fn cli() -> &'static CliData {
    DATA.get_or_init(|| {
        let v: Value =
            serde_json::from_str(include_str!("../data/cli.json")).expect("data/cli.json");
        let s = |k: &str| v[k].as_str().expect("string").to_string();
        CliData {
            version: s("version"),
            main_help: s("main_help"),
            commands: v["commands"]
                .as_object()
                .expect("commands")
                .iter()
                .map(|(k, h)| (k.clone(), h.as_str().expect("help").to_string()))
                .collect(),
            rules: v["rules"]
                .as_array()
                .expect("rules")
                .iter()
                .map(|r| r.as_object().expect("rule").clone())
                .collect(),
        }
    })
}

impl CliData {
    #[must_use]
    pub fn main_help(&self) -> String {
        self.main_help.replace("{version}", &self.version)
    }

    #[must_use]
    pub fn help(&self, command: &str) -> Option<&str> {
        self.commands
            .iter()
            .find(|(k, _)| k == command)
            .map(|(_, h)| h.as_str())
    }

    #[must_use]
    pub fn command_names(&self) -> Vec<&str> {
        self.commands.iter().map(|(k, _)| k.as_str()).collect()
    }
}
