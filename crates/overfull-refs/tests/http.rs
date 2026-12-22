//! How many requests clients that share their hosts have in flight at once.

use overfull_refs::http::{
    HttpClient, HttpGet, HttpSettings, RawResponse, Request, RequestOptions, SystemClock,
    TransportError,
};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[derive(Default)]
struct Seen {
    now: AtomicUsize,
    most: AtomicUsize,
}

struct Slow(Arc<Seen>);

impl HttpGet for Slow {
    fn get(&self, _: &Request<'_>) -> Result<RawResponse, TransportError> {
        let n = self.0.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.0.most.fetch_max(n, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(200));
        self.0.now.fetch_sub(1, Ordering::SeqCst);
        Ok(RawResponse {
            status: 200,
            body: "{}".to_string(),
            content_type: "application/json".to_string(),
            retry_after: None,
        })
    }
}

/// The most requests in flight when six clients each ask `url` once.
fn most_at_once(url: &str, mailto: Option<&str>) -> usize {
    let seen = Arc::new(Seen::default());
    let settings = || HttpSettings {
        mailto: mailto.map(str::to_string),
        crossref_interval_ms: Some(0.0),
        ..HttpSettings::default()
    };
    let client = |s: &Arc<Seen>| {
        HttpClient::new(Box::new(Slow(s.clone())), Rc::new(SystemClock), &settings())
    };
    let hosts = client(&seen).hosts();
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                let mut c = client(&seen);
                c.set_hosts(hosts.clone());
                c.get(url, "application/json", &[], RequestOptions::default())
                    .expect("answer");
            });
        }
    });
    seen.most.load(Ordering::SeqCst)
}

#[test]
fn crossref_takes_three_at_once_only_with_a_contact_address() {
    let crossref = "https://api.crossref.org/works";
    assert_eq!(most_at_once(crossref, Some("a@example.org")), 3);
    assert_eq!(most_at_once(crossref, None), 1);
    assert_eq!(
        most_at_once("https://dblp.org/search", Some("a@example.org")),
        1
    );
}
