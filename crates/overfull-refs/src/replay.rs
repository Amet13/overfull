//! An [`HttpGet`] that answers from recorded responses (`http.json`, as
//! `packages/core/test/fixtures/refs/record.mjs` and `bench/refs/run.mjs --record` write
//! them), so tests and benchmarks run offline. A request without a recording is a network
//! error, kept in `misses`.

use crate::http::{HttpGet, RawResponse, Request, TransportError, host_of};
use regex::Regex;
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;
use url::Url;

/// One recorded response.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recorded {
    pub status: u16,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub retry_after: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    #[serde(default)]
    requests: HashMap<String, Recorded>,
    #[serde(default)]
    host_fallbacks: HashMap<String, Recorded>,
}

/// The recordings, merged.
#[derive(Debug, Default)]
pub struct Recordings {
    requests: HashMap<String, Recorded>,
    host_fallbacks: HashMap<String, Recorded>,
}

impl Recordings {
    /// Merges recording files (later files win), after the default of the TypeScript test
    /// support: unrecorded dblp SPARQL queries replay as unavailable.
    ///
    /// # Errors
    /// A file that is not a recording.
    pub fn from_json(files: &[&str]) -> Result<Self, serde_json::Error> {
        let mut all = Recordings::default();
        all.host_fallbacks.insert(
            "sparql.dblp.org".to_string(),
            Recorded {
                status: 503,
                content_type: "text/plain".to_string(),
                body: String::new(),
                retry_after: None,
            },
        );
        for text in files {
            let store: Store = serde_json::from_str(text)?;
            all.requests.extend(store.requests);
            all.host_fallbacks.extend(store.host_fallbacks);
        }
        Ok(all)
    }
}

/// The key a recording is stored under: the `Accept` header and the URL without `mailto`
/// and `api_key`.
#[must_use]
pub fn fixture_key(url: &str, accept: &str) -> String {
    let Ok(mut u) = Url::parse(url) else {
        return format!("{accept} {url}");
    };
    let kept: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k != "mailto" && k != "api_key")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        u.set_query(None);
    } else {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(kept)
            .finish();
        u.set_query(Some(&query));
    }
    format!("{accept} {u}")
}

/// Replays recordings; `calls` and `misses` are shared with the caller.
#[derive(Debug)]
pub struct ReplayHttp {
    recordings: Rc<Recordings>,
    pub calls: Rc<RefCell<Vec<String>>>,
    pub misses: Rc<RefCell<Vec<String>>>,
}

impl ReplayHttp {
    #[must_use]
    pub fn new(recordings: Rc<Recordings>) -> Self {
        ReplayHttp {
            recordings,
            calls: Rc::default(),
            misses: Rc::default(),
        }
    }
}

impl HttpGet for ReplayHttp {
    fn get(&self, req: &Request<'_>) -> Result<RawResponse, TransportError> {
        self.calls.borrow_mut().push(req.url.to_string());
        let key = fixture_key(req.url, req.accept);
        let hit = self
            .recordings
            .requests
            .get(&key)
            .or_else(|| self.recordings.host_fallbacks.get(&host_of(req.url)));
        let Some(hit) = hit else {
            // Batched arXiv requests (several ids in one id_list) are not recorded: answer
            // "bad request", and each id is looked up on its own, from the recording.
            static BATCH: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"(?i)[?&]id_list=[^&]*(?:,|%2C)").expect("regex"));
            if BATCH.is_match(req.url) {
                return Ok(RawResponse {
                    status: 400,
                    body: String::new(),
                    content_type: "text/plain;charset=UTF-8".to_string(),
                    retry_after: None,
                });
            }
            self.misses.borrow_mut().push(key.clone());
            return Err(TransportError::Network(format!(
                "fetch failed (no fixture for {key})"
            )));
        };
        Ok(RawResponse {
            status: hit.status,
            body: if hit.status == 204 {
                String::new()
            } else {
                hit.body.clone()
            },
            content_type: hit.content_type.clone(),
            retry_after: hit.retry_after.clone().filter(|r| !r.is_empty()),
        })
    }
}
