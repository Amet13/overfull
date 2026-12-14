//! `mcp/stdio.ts`: newline-delimited JSON-RPC over a byte stream (the MCP stdio framing).

use super::protocol::{ERR, Server};
use serde_json::json;
use std::io::Read;

/// A single incoming message may be at most this many bytes.
const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum LineEvent {
    Line(String),
    TooLarge,
}

/// Splits a byte stream into lines; a line over the limit is dropped (one `TooLarge` event).
#[derive(Debug)]
pub struct LineSplitter {
    chunks: Vec<u8>,
    size: usize,
    skipping: bool,
    limit: usize,
}

fn decode_line(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes).into_owned();
    s.strip_suffix('\r').map_or(s.clone(), str::to_string)
}

impl Default for LineSplitter {
    fn default() -> Self {
        Self::new(MAX_MESSAGE_BYTES)
    }
}

impl LineSplitter {
    #[must_use]
    pub fn new(limit: usize) -> Self {
        LineSplitter {
            chunks: Vec::new(),
            size: 0,
            skipping: false,
            limit,
        }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<LineEvent> {
        let mut events = Vec::new();
        let mut start = 0;
        loop {
            let nl = chunk[start..]
                .iter()
                .position(|b| *b == 0x0a)
                .map(|i| i + start);
            let end = nl.unwrap_or(chunk.len());
            let piece = &chunk[start..end];
            if !self.skipping {
                self.size += piece.len();
                if self.size > self.limit {
                    self.skipping = true;
                    self.chunks.clear();
                    events.push(LineEvent::TooLarge);
                } else {
                    self.chunks.extend_from_slice(piece);
                }
            }
            let Some(nl) = nl else { break };
            if !self.skipping {
                let line = decode_line(&self.chunks);
                if !crate::text::js_trim(&line).is_empty() {
                    events.push(LineEvent::Line(line));
                }
            }
            self.chunks.clear();
            self.size = 0;
            self.skipping = false;
            start = nl + 1;
        }
        events
    }

    /// The last line when the stream ends without a trailing newline.
    pub fn end(&mut self) -> Vec<LineEvent> {
        if self.skipping || self.size == 0 {
            return Vec::new();
        }
        let line = decode_line(&self.chunks);
        self.chunks.clear();
        self.size = 0;
        if crate::text::js_trim(&line).is_empty() {
            Vec::new()
        } else {
            vec![LineEvent::Line(line)]
        }
    }
}

/// Reads messages from `input`, answers each through the server, and writes the replies with
/// `write` (one line each). Returns once the input has ended and every reply is written.
pub fn serve_stream(input: &mut dyn Read, write: &dyn Fn(&str), server: &mut Server<'_>) {
    let mut splitter = LineSplitter::default();
    let mut buf = vec![0u8; 65536];
    let mut run = |ev: LineEvent| {
        let reply = match ev {
            LineEvent::TooLarge => Some(
                json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {
                        "code": ERR.invalid_request,
                        "message": format!("Message too large: the limit is {MAX_MESSAGE_BYTES} bytes")
                    }
                })
                .to_string(),
            ),
            LineEvent::Line(l) => server.handle(&l),
        };
        if let Some(r) = reply {
            write(&r);
        }
    };
    loop {
        match input.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                for ev in splitter.push(&buf[..n]) {
                    run(ev);
                }
            }
        }
    }
    for ev in splitter.end() {
        run(ev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_and_drops_blank_ones() {
        let mut s = LineSplitter::default();
        let mut ev = s.push(b"a\r\n\n  \nb");
        ev.extend(s.push(b"c\n"));
        ev.extend(s.end());
        assert_eq!(
            ev,
            vec![LineEvent::Line("a".into()), LineEvent::Line("bc".into())]
        );
    }

    #[test]
    fn drops_a_line_over_the_limit_once() {
        let mut s = LineSplitter::new(4);
        let mut ev = s.push(b"abcdef");
        ev.extend(s.push(b"gh\nok\n"));
        assert_eq!(ev, vec![LineEvent::TooLarge, LineEvent::Line("ok".into())]);
    }
}
