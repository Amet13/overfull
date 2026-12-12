//! `RefsOptions` (`refs/types.ts`), the cache store it holds and the `cached` helper of
//! `refs/cache.ts`.

use crate::cache::{MaxAgeOption, cache_max_age, is_fresh};
use crate::http::{Clock, Fallible, HttpSettings};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Any key/value store; values are JSON.
pub trait RefCache {
    fn get(&self, key: &str) -> Option<Value>;
    fn set(&self, key: &str, value: Value);
}

/// A cache in memory.
#[derive(Debug, Default)]
pub struct MemoryCache {
    map: RefCell<HashMap<String, Value>>,
}

impl MemoryCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// The keys stored, sorted.
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.map.borrow().keys().cloned().collect();
        keys.sort();
        keys
    }
}

impl RefCache for MemoryCache {
    fn get(&self, key: &str) -> Option<Value> {
        self.map.borrow().get(key).cloned()
    }
    fn set(&self, key: &str, value: Value) {
        self.map.borrow_mut().insert(key.to_string(), value);
    }
}

/// Disambiguates title lookups: an author surname and/or publication year.
#[derive(Debug, Clone, Default)]
pub struct LookupHint {
    pub author: Option<String>,
    pub year: Option<f64>,
}

/// What `lookup` reached, for `RefsOptions.on_search`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchOutcome {
    pub searched: Vec<String>,
    pub failures: Vec<crate::verdict::SourceFailure>,
}

/// The settings of a run (`RefsOptions`). Time and the network are not here: they are the
/// `Clock` and `HttpGet` the run is given.
#[derive(Clone, Default)]
pub struct RefsOptions {
    pub mailto: Option<String>,
    pub openalex_key: Option<String>,
    pub semantic_scholar_key: Option<String>,
    pub cache: Option<Rc<dyn RefCache>>,
    pub cache_max_age_days: Option<MaxAgeOption>,
    pub refresh: bool,
    pub on_progress: Option<Rc<dyn Fn(usize, usize)>>,
    pub timeout_ms: Option<u64>,
    pub offline: bool,
    pub sources: Option<Vec<String>>,
    pub require_provenance: bool,
    pub check_retractions: bool,
    pub ignore: Vec<String>,
    pub signal: Option<Arc<AtomicBool>>,
    pub arxiv_interval_ms: Option<f64>,
    pub crossref_interval_ms: Option<f64>,
    pub dblp_sparql_interval_ms: Option<f64>,
    pub retry_delay_ms: Option<f64>,
    pub hint: Option<LookupHint>,
    pub title_budget_ms: Option<f64>,
    pub on_search: Option<Rc<dyn Fn(&SearchOutcome)>>,
    pub on_unavailable: Option<Rc<dyn Fn(&str, &str)>>,
}

impl RefsOptions {
    /// The network settings of the client.
    #[must_use]
    pub fn http_settings(&self) -> HttpSettings {
        HttpSettings {
            timeout_ms: self.timeout_ms,
            retry_delay_ms: self.retry_delay_ms,
            mailto: self.mailto.clone(),
            semantic_scholar_key: self
                .semantic_scholar_key
                .as_deref()
                .is_some_and(|k| !k.is_empty()),
            arxiv_interval_ms: self.arxiv_interval_ms,
            crossref_interval_ms: self.crossref_interval_ms,
            dblp_sparql_interval_ms: self.dblp_sparql_interval_ms,
            signal: self.signal.clone(),
            on_unavailable: self.on_unavailable.clone(),
        }
    }

    /// `sourceAllowed`: true when the `sources` allow-list lets this index be queried.
    #[must_use]
    pub fn allows(&self, source: &str) -> bool {
        self.sources
            .as_ref()
            .is_none_or(|list| list.iter().any(|s| s == source))
    }

    /// The resolved cache lifetimes.
    #[must_use]
    pub fn max_age(&self) -> crate::cache::CacheMaxAge {
        cache_max_age(self.cache_max_age_days.unwrap_or(MaxAgeOption::Unset))
    }
}

/// `cached`: the stored value when it is fresh, else the computed one (stored with the time).
/// `value` must be a JSON object.
///
/// # Errors
/// What `compute` fails with.
pub fn cached(
    opts: &RefsOptions,
    clock: &Rc<dyn Clock>,
    key: &str,
    is_negative: fn(&Value) -> bool,
    compute: impl FnOnce() -> Fallible<Value>,
) -> Fallible<Value> {
    if let Some(cache) = &opts.cache
        && !opts.refresh
        && let Some(Value::Object(hit)) = cache.get(key)
    {
        let mut value = hit;
        let cached_at = value.remove("cachedAt").and_then(|v| v.as_f64());
        let value = Value::Object(value);
        if is_fresh(
            cached_at,
            is_negative(&value),
            opts.max_age(),
            clock.now_ms(),
        ) {
            return Ok(value);
        }
    }
    let value = compute()?;
    if let Some(cache) = &opts.cache {
        let mut stored: Map<String, Value> = value.as_object().cloned().unwrap_or_default();
        stored.insert("cachedAt".to_string(), ms_value(clock.now_ms()));
        cache.set(key, Value::Object(stored));
    }
    Ok(value)
}

/// A millisecond count as the integer JSON number `Date.now()` gives.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn ms_value(ms: f64) -> Value {
    if ms.fract() == 0.0 && ms.abs() < 9e15 {
        Value::from(ms as i64)
    } else {
        Value::from(ms)
    }
}
