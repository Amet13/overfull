//! `paperlock check` findings in the report, with a stand-in `paperlock` on `PATH`.
#![cfg(unix)]

use overfull_cli::paperlock::check;
use overfull_cli::tools::Env;
use overfull_model::{CheckStatus, Report, ReportStatus, Severity};
use overfull_report::format_json;
use overfull_report::sarif::{SarifOptions, format_sarif};
use std::os::unix::fs::PermissionsExt;

fn env(bin: &std::path::Path) -> Env {
    Env::from([("PATH".into(), format!("{}:/bin", bin.display()))])
}

#[test]
fn findings_are_shown_only_for_a_project_with_paperlock_toml() {
    let dir = std::env::temp_dir().join(format!("overfull-paperlock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (root, bin) = (dir.join("paper"), dir.join("bin"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(root.join("main.tex"), "").unwrap();
    let root_s = root.to_str().unwrap();

    assert!(check(root_s, "main.tex", &env(&bin), false).is_none());
    let asked = check(root_s, "main.tex", &env(&bin), true).unwrap();
    assert_eq!(asked.status, CheckStatus::Skipped);

    std::fs::write(root.join("paperlock.toml"), "").unwrap();
    let missing = check(root_s, "main.tex", &env(&bin), false).unwrap();
    assert!(missing.skipped_reason.unwrap().contains("not on PATH"));

    let tool = bin.join("paperlock");
    let script = |body: &str| {
        std::fs::write(&tool, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    script(
        r#"echo '[{"tool":"paperlock","file":"./main.tex","line":3,"rule":"stale-number","severity":"error","fix_hint":"Run paperlock fix","docs_url":"https://example.org","message":"71.2 should be 71.4"}]'"#,
    );
    let found = check(root_s, "main.tex", &env(&bin), false).unwrap();
    assert_eq!(found.status, CheckStatus::Fail);
    let p = &found.problems[0];
    assert_eq!(
        (p.rule.as_str(), p.severity),
        ("stale-number", Severity::Error)
    );
    assert_eq!(p.location.as_ref().unwrap().line, Some(3));
    assert_eq!(
        p.location.as_ref().unwrap().file.as_deref(),
        Some("main.tex")
    );

    // The report links to paperlock's page, not to a rule page this site does not have, and
    // keeps the shared name of the hint.
    let report = Report {
        tool: "overfull".into(),
        version: "0".into(),
        target: None,
        assumed: None,
        status: ReportStatus::Fail,
        checks: vec![found.clone()],
    };
    let json: serde_json::Value = serde_json::from_str(&format_json(&report)).unwrap();
    let f = &json["findings"][0];
    assert_eq!(f["docs_url"], "https://example.org");
    assert_eq!(f["fix_hint"], "Run paperlock fix");
    assert_eq!(f["fix"], "Run paperlock fix");
    let sarif = format_sarif(&report, &SarifOptions::default(), &|_| None);
    let sarif: serde_json::Value = serde_json::from_str(&sarif).unwrap();
    assert_eq!(
        sarif["runs"][0]["tool"]["driver"]["rules"][0]["helpUri"],
        "https://example.org"
    );

    script("echo 'paperlock.toml: bad key' >&2; exit 2");
    let broken = check(root_s, "main.tex", &env(&bin), false).unwrap();
    assert!(broken.problems[0].message.contains("bad key"), "{broken:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}
