//! A blocking [`HttpGet`] over `ureq` (rustls), behind the `ureq` feature. No async runtime.

use crate::http::{HttpGet, RawResponse, Request, TransportError};
use std::time::Duration;
use ureq::Error;
use ureq::Timeout;

/// The real network.
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .user_agent("overfull (github.com/Amet13/overfull)")
            .build();
        UreqHttp {
            agent: ureq::Agent::new_with_config(config),
        }
    }
}

impl UreqHttp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

fn transport_error(err: &Error) -> TransportError {
    match err {
        Error::Timeout(Timeout::Global) => TransportError::Timeout { total: true },
        Error::Timeout(_) => TransportError::Timeout { total: false },
        other => TransportError::Network(other.to_string()),
    }
}

impl HttpGet for UreqHttp {
    fn get(&self, req: &Request<'_>) -> Result<RawResponse, TransportError> {
        let mut request = self
            .agent
            .get(req.url)
            .config()
            .timeout_global(Some(Duration::from_millis(req.total_ms)))
            .timeout_recv_response(Some(Duration::from_millis(req.first_byte_ms)))
            .build()
            .header("Accept", req.accept);
        for (name, value) in req.headers {
            request = request.header(name, value);
        }
        let mut response = request.call().map_err(|e| transport_error(&e))?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let content_type = header("content-type").unwrap_or_default();
        let retry_after = header("retry-after");
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| transport_error(&e))?;
        Ok(RawResponse {
            status,
            body,
            content_type,
            retry_after,
        })
    }
}
