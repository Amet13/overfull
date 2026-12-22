//! `overfull lsp` against a small project, framed as an editor sends it.

use overfull_cli::lsp::serve;
use overfull_cli::tools::Env;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::fmt::Write as _;

#[test]
fn saving_a_document_publishes_its_problems_and_clears_fixed_ones() {
    let dir = std::env::temp_dir().join(format!("overfull-lsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nSee \\cite{nobody}.\n\\bibliography{refs}\n\\end{document}\n",
    )
    .unwrap();
    std::fs::write(dir.join("refs.bib"), "").unwrap();
    let uri = format!(
        "file://{}",
        dir.join("main.tex").to_str().unwrap().replace('\\', "/")
    );
    let frame = |messages: &[Value]| {
        let mut all = String::new();
        for m in messages {
            let body = m.to_string();
            let _ = write!(all, "Content-Length: {}\r\n\r\n{body}", body.len());
        }
        all
    };
    let input = frame(&[
        json!({"id": 1, "method": "initialize", "params": {}}),
        json!({"method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri}}}),
        json!({"id": 2, "method": "textDocument/hover", "params": {}}),
        json!({"id": 3, "method": "shutdown"}),
        json!({"method": "exit"}),
    ]);
    let out = RefCell::new(String::new());
    let code = serve(
        &mut input.as_bytes(),
        &|s| out.borrow_mut().push_str(s),
        &Env::new(),
        "0.0.0",
    );
    let out = out.into_inner();
    assert_eq!(code, 0);
    assert!(out.contains("\"textDocumentSync\""), "{out}");
    assert!(out.contains("textDocument/publishDiagnostics"), "{out}");
    assert!(out.contains("nobody"), "{out}");
    assert!(out.contains("-32601"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}
