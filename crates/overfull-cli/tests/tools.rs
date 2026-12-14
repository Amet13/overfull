use overfull_cli::tools::*;
use std::collections::HashMap;

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}
fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn bind_mount_quotes_like_docker_csv() {
    assert_eq!(
        bind_mount("/p", false),
        v(&["--mount", "type=bind,source=/p,target=/work"])
    );
    assert_eq!(
        bind_mount("/p", true)[1],
        "type=bind,source=/p,target=/work,readonly"
    );
    assert_eq!(
        bind_mount("/a,b", false)[1],
        "type=bind,\"source=/a,b\",target=/work"
    );
    assert_eq!(
        bind_mount("/a\"b", false)[1],
        "type=bind,\"source=/a\"\"b\",target=/work"
    );
}

#[test]
fn docker_args() {
    let a = docker_run_args(
        "img",
        "/p",
        &v(&["latexmk", "x.tex"]),
        Some("sub\\dir"),
        &[("K".into(), "V".into()), ("HOME".into(), "/h".into())],
    );
    let tail: Vec<&str> = a.iter().map(String::as_str).collect();
    let i = tail.iter().position(|s| *s == "-e").unwrap();
    assert_eq!(&tail[..2], ["run", "--rm"]);
    assert!(
        tail[i..].starts_with(&["-e", "HOME=/h", "-e", "K=V", "--mount"]),
        "{tail:?}"
    );
    assert!(tail.ends_with(&["-w", "/work/sub/dir", "img", "latexmk", "x.tex"]));
    let t = docker_tool_args("img", "/p", "pdffonts", &v(&["a.pdf"]));
    assert!(t.windows(2).any(|w| w == ["--network", "none"]));
    assert!(t.windows(2).any(|w| w == ["--entrypoint", "pdffonts"]));
    assert!(t.ends_with(&v(&["img", "a.pdf"])));
    assert!(t.iter().any(|s| s.ends_with(",readonly")));
}

#[test]
fn windows_quoting_and_image_errors() {
    assert_eq!(quote_windows_arg("a b").unwrap(), "\"a b\"");
    assert_eq!(quote_windows_arg("").unwrap(), "\"\"");
    assert_eq!(quote_windows_arg("ab").unwrap(), "ab");
    assert_eq!(
        quote_windows_arg("a&b").unwrap_err(),
        "Unsupported character in argument: a&b"
    );
    assert!(image_unavailable("Error: Manifest Unknown"));
    assert!(!image_unavailable("timeout"));
    assert!(image_unavailable_message("x:1").starts_with("The image x:1 is not available."));
    assert!(docker_disabled(&env(&[("OVERFULL_NO_DOCKER", "1")])));
    assert!(!docker_available(&env(&[("OVERFULL_NO_DOCKER", "1")])));
}

#[cfg(unix)]
#[test]
fn which_skips_relative_entries_and_run_captures() {
    let e = env(&[("PATH", "bin:.:/bin:/usr/bin")]);
    assert!(which("sh", &e, false, false).unwrap().ends_with("/sh"));
    assert_eq!(which("definitely-not-a-tool", &e, false, false), None);
    assert_eq!(which("sh", &env(&[("PATH", "bin")]), false, false), None);
    let r = run(
        "sh",
        &v(&["-c", "echo out; echo err >&2; exit 3"]),
        &RunOptions {
            env: Some(&e),
            ..RunOptions::default()
        },
    );
    assert_eq!(
        (r.code, r.stdout.as_str(), r.stderr.as_str()),
        (3, "out\n", "err\n")
    );
    let r = run("nope-nope", &[], &RunOptions::default());
    assert_eq!(r.code, 127);
    assert_eq!(r.error.as_deref(), Some("nope-nope was not found on PATH"));
    let r = run(
        "sh",
        &v(&["-c", "exec sleep 5"]),
        &RunOptions {
            env: Some(&e),
            timeout_ms: Some(100),
            ..RunOptions::default()
        },
    );
    assert_eq!(r.code, 124);
}
