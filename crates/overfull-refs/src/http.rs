//! Polite HTTP, ported from `packages/core/src/refs/http.ts`: first-byte (4 s) and total
//! (10 s) timeouts, one retry on 429/5xx honoring `Retry-After`, per-host minimum spacing,
//! and a per-host circuit breaker (after 2 consecutive timeouts, network errors or 5xx
//! answers the host is skipped for the rest of the run).
//!
//! The network is the [`HttpGet`] trait and time is the [`Clock`] trait, so tests replay
//! recordings with a virtual clock. Clients that share one [`Hosts`] (the workers of
//! `verify_entries_parallel`) share the spacing and the breaker, and have one request to
//! a host in flight at a time ([`CROSSREF_POLITE_IN_FLIGHT`] to CrossRef with a `mailto`).

use crate::sources::js_number;
use serde_json::Value;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

const MAX_RETRY_AFTER_MS: f64 = 30_000.0;
/// What CrossRef's polite pool allows at once (its `x-concurrency-limit`); requests still
/// start at least the host's interval apart.
const CROSSREF_POLITE_IN_FLIGHT: usize = 3;
/// Consecutive failures (timeout, network error, 5xx) that take a host out for the run.
const BREAKER_THRESHOLD: u32 = 2;
/// Time allowed until response headers arrive.
const FIRST_BYTE_TIMEOUT_MS: u64 = 4000;
/// Hosts that run the whole search before they send headers: they get the whole timeout.
const SLOW_FIRST_BYTE_HOSTS: [&str; 2] = ["www.ebi.ac.uk", "sparql.dblp.org"];
const CROSSREF: &str = "api.crossref.org";
const DBLP_SPARQL: &str = "sparql.dblp.org";

/// A source could not give a definitive answer (network, timeout, 5xx, bot wall).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUnavailable {
    pub host: String,
    pub message: String,
}

impl SourceUnavailable {
    #[must_use]
    pub fn new(host: &str, message: impl Into<String>) -> Self {
        SourceUnavailable {
            host: host.to_string(),
            message: message.into(),
        }
    }
}

/// What can stop a lookup: a source that gave no answer, or the run being cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefsError {
    Unavailable(SourceUnavailable),
    Aborted,
}

impl From<SourceUnavailable> for RefsError {
    fn from(e: SourceUnavailable) -> Self {
        RefsError::Unavailable(e)
    }
}

pub type Fallible<T> = Result<T, RefsError>;

/// `failureReason`: the text a failed source is reported with.
#[must_use]
pub fn failure_reason(err: &RefsError) -> String {
    match err {
        RefsError::Unavailable(e) => e.message.clone(),
        RefsError::Aborted => "unexpected error: Error: aborted".to_string(),
    }
}

/// "{host} returned unexpected data".
#[must_use]
pub fn unexpected_data(host: &str) -> RefsError {
    RefsError::Unavailable(SourceUnavailable::new(
        host,
        format!("{host} returned unexpected data"),
    ))
}

/// One GET request as the client sends it.
#[derive(Debug, Clone)]
pub struct Request<'a> {
    pub url: &'a str,
    pub accept: &'a str,
    /// Extra headers (the `Accept` header is separate).
    pub headers: &'a [(String, String)],
    /// Time allowed until the response headers arrive.
    pub first_byte_ms: u64,
    /// Time allowed for the whole request, body included.
    pub total_ms: u64,
}

/// A final HTTP answer (redirects followed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawResponse {
    pub status: u16,
    pub body: String,
    pub content_type: String,
    pub retry_after: Option<String>,
}

/// Why a request got no HTTP answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// `total` is true when the whole-request time ran out, false for the first-byte time.
    Timeout { total: bool },
    /// Connection, TLS or protocol error, with the message the reason shows.
    Network(String),
}

/// The network: one GET, blocking. Any final HTTP status is a response, not an error.
pub trait HttpGet {
    /// # Errors
    /// A timeout or a network error.
    fn get(&self, req: &Request<'_>) -> Result<RawResponse, TransportError>;
}

/// Time, injectable so tests need neither real waiting nor the wall clock.
pub trait Clock {
    /// Milliseconds since the epoch (`Date.now()`).
    fn now_ms(&self) -> f64;
    /// Waits.
    fn sleep_ms(&self, ms: f64);
}

/// The wall clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> f64 {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        #[allow(clippy::cast_precision_loss)]
        let ms = since.as_millis() as f64;
        ms
    }
    fn sleep_ms(&self, ms: f64) {
        if ms > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(ms / 1000.0));
        }
    }
}

/// A clock that moves only when something sleeps (or `advance` is called).
#[derive(Debug, Default)]
pub struct ManualClock {
    now: Cell<f64>,
    slept: Cell<f64>,
}

impl ManualClock {
    #[must_use]
    pub fn new(start_ms: f64) -> Self {
        ManualClock {
            now: Cell::new(start_ms),
            slept: Cell::new(0.0),
        }
    }
    pub fn advance(&self, ms: f64) {
        self.now.set(self.now.get() + ms);
    }
    /// Total time slept so far.
    #[must_use]
    pub fn slept_ms(&self) -> f64 {
        self.slept.get()
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> f64 {
        self.now.get()
    }
    fn sleep_ms(&self, ms: f64) {
        if ms > 0.0 {
            self.now.set(self.now.get() + ms);
            self.slept.set(self.slept.get() + ms);
        }
    }
}

/// Per-request options of [`HttpClient::get`].
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestOptions {
    /// Time allowed for this request, headers included (default: the client's timeout).
    pub timeout_ms: Option<u64>,
    /// A request whose failure loses nothing: no retry, no breaker count, no report.
    pub best_effort: bool,
}

/// A final HTTP answer as the sources read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub content_type: String,
}

/// The settings of the client (the network-related part of `RefsOptions`).
#[derive(Clone, Default)]
pub struct HttpSettings {
    pub timeout_ms: Option<u64>,
    pub retry_delay_ms: Option<f64>,
    pub mailto: Option<String>,
    pub semantic_scholar_key: bool,
    pub arxiv_interval_ms: Option<f64>,
    pub crossref_interval_ms: Option<f64>,
    pub dblp_sparql_interval_ms: Option<f64>,
    pub signal: Option<Arc<AtomicBool>>,
    pub on_unavailable: Option<Rc<dyn Fn(&str, &str)>>,
}

/// What is known about each host: when it may be asked next, and whether it is out.
#[derive(Debug, Default)]
pub struct Hosts {
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    down: Mutex<HashMap<String, String>>,
    failures: Mutex<HashMap<String, u32>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The requests to one host.
#[derive(Debug, Default)]
struct Slot {
    /// The earliest start of the next request; held locked while one waits to start.
    next: Mutex<f64>,
    in_flight: Mutex<usize>,
    landed: Condvar,
}

impl Slot {
    /// Waits until fewer than `limit` requests are in flight; counts one until the
    /// returned value is dropped.
    fn enter(&self, limit: usize) -> InFlight<'_> {
        let mut n = self
            .landed
            .wait_while(lock(&self.in_flight), |n| *n >= limit)
            .unwrap_or_else(PoisonError::into_inner);
        *n += 1;
        InFlight(self)
    }
}

struct InFlight<'a>(&'a Slot);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        *lock(&self.0.in_flight) -= 1;
        self.0.landed.notify_one();
    }
}

impl Hosts {
    fn slot(&self, host: &str) -> Arc<Slot> {
        lock(&self.slots)
            .entry(host.to_string())
            .or_default()
            .clone()
    }
}

/// The polite HTTP client.
pub struct HttpClient {
    transport: Box<dyn HttpGet>,
    clock: Rc<dyn Clock>,
    timeout_ms: u64,
    first_byte_ms: u64,
    retry_delay_ms: f64,
    signal: Option<Arc<AtomicBool>>,
    intervals: HashMap<String, f64>,
    crossref_in_flight: usize,
    hosts: Arc<Hosts>,
    on_unavailable: Option<Rc<dyn Fn(&str, &str)>>,
}

/// `new URL(url).host`.
#[must_use]
pub fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| match (u.host_str(), u.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default()
}

/// `retryAfterMs`: the wait a `Retry-After` header asks for (seconds, or an HTTP date
/// relative to `now_ms`), at most 30 s; `fallback` when it is absent or unreadable.
#[must_use]
pub fn retry_after_ms(header: Option<&str>, fallback: f64, now_ms: f64) -> f64 {
    let Some(header) = header else {
        return fallback;
    };
    if let Some(seconds) = js_number(&Value::String(header.to_string())).filter(|s| s.is_finite()) {
        return (seconds * 1000.0).clamp(0.0, MAX_RETRY_AFTER_MS);
    }
    if let Some(date) = crate::jsdate::parse(header) {
        return (date - now_ms).clamp(0.0, MAX_RETRY_AFTER_MS);
    }
    fallback
}

impl HttpClient {
    /// A client over `transport`, timed by `clock`.
    #[must_use]
    pub fn new(transport: Box<dyn HttpGet>, clock: Rc<dyn Clock>, s: &HttpSettings) -> Self {
        let timeout_ms = s.timeout_ms.unwrap_or(10_000);
        let polite = s.mailto.as_deref().is_some_and(|m| !m.is_empty());
        let crossref_interval = if polite { 350.0 } else { 1100.0 };
        let mut intervals = HashMap::new();
        intervals.insert(
            "export.arxiv.org".to_string(),
            s.arxiv_interval_ms.unwrap_or(3000.0),
        );
        intervals.insert(
            CROSSREF.to_string(),
            s.crossref_interval_ms.unwrap_or(crossref_interval),
        );
        if s.semantic_scholar_key {
            intervals.insert("api.semanticscholar.org".to_string(), 1100.0);
        }
        intervals.insert(
            DBLP_SPARQL.to_string(),
            s.dblp_sparql_interval_ms.unwrap_or(1000.0),
        );
        HttpClient {
            transport,
            clock,
            timeout_ms,
            first_byte_ms: FIRST_BYTE_TIMEOUT_MS.min(timeout_ms),
            retry_delay_ms: s.retry_delay_ms.unwrap_or(1000.0),
            signal: s.signal.clone(),
            intervals,
            crossref_in_flight: if polite { CROSSREF_POLITE_IN_FLIGHT } else { 1 },
            hosts: Arc::default(),
            on_unavailable: s.on_unavailable.clone(),
        }
    }

    /// The clock the client waits with.
    #[must_use]
    pub fn clock(&self) -> &Rc<dyn Clock> {
        &self.clock
    }

    /// True once the run was cancelled.
    #[must_use]
    pub fn aborted(&self) -> bool {
        self.signal
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Relaxed))
    }

    /// Why the host is out for the rest of this run; `None` while it is usable.
    #[must_use]
    pub fn down_reason(&self, host: &str) -> Option<String> {
        lock(&self.hosts.down).get(host).cloned()
    }

    /// The per-host state, to hand to another client with [`HttpClient::set_hosts`].
    #[must_use]
    pub fn hosts(&self) -> Arc<Hosts> {
        self.hosts.clone()
    }

    pub fn set_hosts(&mut self, hosts: Arc<Hosts>) {
        self.hosts = hosts;
    }

    /// Marks a host as unusable for the rest of this run (e.g. a bot challenge).
    pub fn mark_down(&mut self, host: &str, reason: &str) {
        lock(&self.hosts.down).insert(host.to_string(), reason.to_string());
    }

    /// GET with the given Accept header. Any final HTTP status is a response (callers
    /// decide what 404 means); `Err` when no definitive answer was obtained.
    ///
    /// # Errors
    /// [`RefsError::Unavailable`] when the host gave no definitive answer, [`RefsError::Aborted`]
    /// when the run was cancelled.
    pub fn get(
        &mut self,
        url: &str,
        accept: &str,
        headers: &[(String, String)],
        opts: RequestOptions,
    ) -> Fallible<HttpResponse> {
        let host = host_of(url);
        let result = self
            .acquire(&host)
            .and_then(|()| self.get_once(url, accept, &host, headers, opts));
        if let Err(RefsError::Unavailable(e)) = &result
            && !opts.best_effort
            && let Some(f) = &self.on_unavailable
        {
            f(&host, &e.message);
        }
        result
    }

    fn unavailable(host: &str, message: impl Into<String>) -> RefsError {
        RefsError::Unavailable(SourceUnavailable::new(host, message))
    }

    fn get_once(
        &mut self,
        url: &str,
        accept: &str,
        host: &str,
        headers: &[(String, String)],
        opts: RequestOptions,
    ) -> Fallible<HttpResponse> {
        let mut res = self.attempt(url, accept, host, headers, opts)?;
        if res.status == 429 && is_budget_message(&res.body) {
            // A used-up daily budget does not come back after a retry: fail fast for the run.
            let reason = format!("{host} answered HTTP 429: daily request budget used up");
            self.mark_down(host, &reason);
            return Err(Self::unavailable(host, reason));
        }
        if opts.best_effort && (res.status == 429 || res.status >= 500) {
            return Err(Self::unavailable(
                host,
                format!("{host} answered HTTP {}", res.status),
            ));
        }
        if res.status >= 500 {
            self.record_failure(host, &format!("{host} answered HTTP {}", res.status));
        }
        if res.status == 429 || res.status >= 500 {
            if let Some(reason) = self.down_reason(host) {
                return Err(Self::unavailable(host, reason));
            }
            let wait = retry_after_ms(
                res.retry_after.as_deref(),
                self.retry_delay_ms,
                self.clock.now_ms(),
            );
            // Other clients of these hosts wait it out too.
            {
                let slot = self.hosts.slot(host);
                let mut next = lock(&slot.next);
                *next = next.max(self.clock.now_ms() + wait);
            }
            self.sleep(wait)?;
            res = self.attempt(url, accept, host, headers, opts)?;
        }
        if res.status == 429 || res.status >= 500 {
            let reason = format!("{host} answered HTTP {}", res.status);
            // A 5xx was counted above; a repeated 429 counts once here.
            if res.status == 429 || self.down_reason(host).is_none() {
                self.record_failure(host, &reason);
            }
            let message = self.down_reason(host).unwrap_or(reason);
            return Err(Self::unavailable(host, message));
        }
        lock(&self.hosts.failures).remove(host);
        Ok(HttpResponse {
            status: res.status,
            body: res.body,
            content_type: res.content_type,
        })
    }

    /// Fails when the host is down or the run was cancelled.
    fn acquire(&self, host: &str) -> Fallible<()> {
        if let Some(reason) = self.down_reason(host) {
            return Err(Self::unavailable(host, reason));
        }
        if self.aborted() {
            return Err(RefsError::Aborted);
        }
        Ok(())
    }

    /// Consecutive failures take a host out for the rest of the run.
    fn record_failure(&mut self, host: &str, reason: &str) {
        let n = {
            let mut failures = lock(&self.hosts.failures);
            let n = failures.entry(host.to_string()).or_default();
            *n += 1;
            *n
        };
        if n >= BREAKER_THRESHOLD && self.down_reason(host).is_none() {
            self.mark_down(
                host,
                &format!("{reason} (repeatedly; skipped for the rest of this run)"),
            );
        }
    }

    fn sleep(&self, ms: f64) -> Fallible<()> {
        if ms <= 0.0 {
            return Ok(());
        }
        self.clock.sleep_ms(ms);
        if self.aborted() {
            return Err(RefsError::Aborted);
        }
        Ok(())
    }

    /// Waits for the host's next slot; `next` is that host's locked slot.
    fn throttle(&self, host: &str, next: &mut f64) -> Fallible<()> {
        let now = self.clock.now_ms();
        let slot = now.max(*next);
        let interval = self.intervals.get(host).copied().unwrap_or(0.0);
        if interval > 0.0 {
            *next = slot + interval;
        }
        self.sleep(slot - now)
    }

    fn attempt(
        &mut self,
        url: &str,
        accept: &str,
        host: &str,
        headers: &[(String, String)],
        opts: RequestOptions,
    ) -> Fallible<RawResponse> {
        if self.aborted() {
            return Err(RefsError::Aborted);
        }
        // The host's limit holds however many clients share the hosts.
        let slot = self.hosts.slot(host);
        let limit = if host == CROSSREF {
            self.crossref_in_flight
        } else {
            1
        };
        let in_flight = slot.enter(limit);
        // Another client may have taken the host out while this one waited.
        self.acquire(host)?;
        self.throttle(host, &mut lock(&slot.next))?;
        // A request with its own time limit (a batch) may send its headers late, too.
        let total_ms = opts.timeout_ms.unwrap_or(self.timeout_ms);
        let first_byte_ms = if opts.timeout_ms.is_some() || SLOW_FIRST_BYTE_HOSTS.contains(&host) {
            total_ms
        } else {
            self.first_byte_ms
        };
        let request = Request {
            url,
            accept,
            headers,
            first_byte_ms,
            total_ms,
        };
        let answer = self.transport.get(&request);
        drop(in_flight);
        match answer {
            Ok(res) => Ok(res),
            Err(err) => {
                if self.aborted() {
                    return Err(RefsError::Aborted);
                }
                let why = match err {
                    TransportError::Timeout { total } => {
                        format!(
                            "timed out after {} ms",
                            if total { total_ms } else { first_byte_ms }
                        )
                    }
                    TransportError::Network(message) => format!("network error ({message})"),
                };
                let reason = format!("{host}: {why}");
                if !opts.best_effort {
                    self.record_failure(host, &reason);
                }
                Err(Self::unavailable(host, reason))
            }
        }
    }
}

/// `/daily|budget|quota|per day|credits/i`.
fn is_budget_message(body: &str) -> bool {
    use regex::Regex;
    use std::sync::LazyLock;
    static BUDGET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i-u:daily|budget|quota|per day|credits)").expect("regex"));
    BUDGET.is_match(body)
}

/// GET + JSON.parse. A non-JSON body (bot walls answer 200/202 with HTML) takes the host
/// out for the rest of the run. `None` data for 404 and 410.
///
/// # Errors
/// [`RefsError`] as for [`HttpClient::get`], plus "non-JSON page" and "unexpected data".
pub fn get_json(
    client: &mut HttpClient,
    url: &str,
    accept: &str,
    headers: &[(String, String)],
) -> Fallible<(u16, Option<Value>)> {
    let res = client.get(url, accept, headers, RequestOptions::default())?;
    if res.status == 404 || res.status == 410 {
        return Ok((res.status, None));
    }
    let host = host_of(url);
    if !(200..300).contains(&res.status) {
        return Err(RefsError::Unavailable(SourceUnavailable::new(
            &host,
            format!("{host} answered HTTP {}", res.status),
        )));
    }
    let Ok(data) = serde_json::from_str::<Value>(&res.body) else {
        let reason = format!(
            "{host} returned a non-JSON page (HTTP {}); it may be blocking automated requests",
            res.status
        );
        client.mark_down(&host, &reason);
        return Err(RefsError::Unavailable(SourceUnavailable::new(
            &host, reason,
        )));
    };
    // Every source answers with a JSON object; anything else is not an answer.
    if !data.is_object() {
        return Err(unexpected_data(&host));
    }
    Ok((res.status, Some(data)))
}

/// The list at `value` in a source's answer. Absent is `[]` only where the API leaves an
/// empty list out (`optional`); anything else that is not an array is unexpected data.
///
/// # Errors
/// "unexpected data" for `host`.
pub fn list_in<'a>(host: &str, value: Option<&'a Value>, optional: bool) -> Fallible<&'a [Value]> {
    match value {
        Some(Value::Array(a)) => Ok(a),
        None if optional => Ok(&[]),
        _ => Err(unexpected_data(host)),
    }
}
