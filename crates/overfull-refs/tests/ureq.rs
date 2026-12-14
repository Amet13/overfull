//! The ureq transport against a local server (feature `ureq`).
#![cfg(feature = "ureq")]

use overfull_refs::ureq_client::UreqHttp;
use overfull_refs::{HttpGet, Request, TransportError};
use std::io::{Read, Write};
use std::net::TcpListener;

fn serve(response: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://{addr}/x")
}

fn request(url: &str) -> Request<'_> {
    Request {
        url,
        accept: "application/json",
        headers: &[],
        first_byte_ms: 2000,
        total_ms: 2000,
    }
}

#[test]
fn an_http_status_is_a_response_with_its_headers() {
    let url = serve(
        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: text/plain\r\nRetry-After: 7\r\nContent-Length: 4\r\nConnection: close\r\n\r\nslow",
    );
    let res = UreqHttp::new().get(&request(&url)).unwrap();
    assert_eq!(res.status, 429);
    assert_eq!(res.body, "slow");
    assert_eq!(res.content_type, "text/plain");
    assert_eq!(res.retry_after.as_deref(), Some("7"));
}

#[test]
fn a_refused_connection_is_a_network_error() {
    let url = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/x", l.local_addr().unwrap())
    };
    let err = UreqHttp::new().get(&request(&url)).unwrap_err();
    assert!(matches!(err, TransportError::Network(_)), "{err:?}");
}
