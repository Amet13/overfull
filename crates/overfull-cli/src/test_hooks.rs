//! Test hooks of the reference lookups, honoured only in a test run (`VITEST` or
//! `NODE_ENV=test` in the real process environment, like the TypeScript's `testRefsTiming`), so a
//! stray variable never makes the CLI impolite to the indexes or hides the real network.
//!
//! - `OVERFULL_TEST_NO_SPACING=1` removes the request spacing and the retry delay.
//! - `OVERFULL_TEST_RECORDINGS` names comma-separated recording files
//!   (`packages/core/test/fixtures/refs/http.json` and friends): the lookups answer from them
//!   and never touch the network. `scripts/cli-differential-replay.mjs` gives the Node.js CLI
//!   the same behaviour, so `scripts/cli-differential.mjs` compares both offline.

use crate::io::{CliError, Io};
use overfull_refs::RefsOptions;
use overfull_refs::http::HttpGet;
use overfull_refs::replay::{Recordings, ReplayHttp};
use overfull_refs::ureq_client::UreqHttp;
use std::rc::Rc;

fn test_run() -> bool {
    std::env::var("VITEST").is_ok_and(|v| !v.is_empty())
        || std::env::var("NODE_ENV").is_ok_and(|v| v == "test")
}

/// Removes the spacing between requests when the test environment asks for it.
pub fn refs_timing(io: &Io, opts: &mut RefsOptions) {
    if test_run() && io.env.get("OVERFULL_TEST_NO_SPACING").map(String::as_str) == Some("1") {
        opts.arxiv_interval_ms = Some(0.0);
        opts.crossref_interval_ms = Some(0.0);
        opts.dblp_sparql_interval_ms = Some(0.0);
        opts.retry_delay_ms = Some(0.0);
    }
}

/// The network for reference lookups: the recordings, in a test run that names some, else the
/// real network.
///
/// # Errors
/// A usage error when a recording file cannot be read or parsed.
pub fn refs_transport(io: &Io) -> Result<Box<dyn HttpGet>, CliError> {
    if test_run()
        && let Some(list) = io
            .env
            .get("OVERFULL_TEST_RECORDINGS")
            .filter(|l| !l.is_empty())
    {
        let mut texts = Vec::new();
        for file in list.split(',') {
            texts.push(
                std::fs::read_to_string(file).map_err(|e| {
                    CliError::Usage(format!("OVERFULL_TEST_RECORDINGS: {file}: {e}"))
                })?,
            );
        }
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let recordings = Recordings::from_json(&refs)
            .map_err(|e| CliError::Usage(format!("OVERFULL_TEST_RECORDINGS: {e}")))?;
        return Ok(Box::new(ReplayHttp::new(Rc::new(recordings))));
    }
    Ok(Box::new(UreqHttp::new()))
}
