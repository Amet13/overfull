//! The `.aux` of a build that stopped early does not say which entries are cited.

use overfull_cli::check::{CheckOptions, run_check};

#[test]
fn a_stopped_build_does_not_hide_the_entries() {
    let dir = std::env::temp_dir().join(format!("overfull-stopped-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write(
        "main.tex",
        "\\documentclass{article}\n\\usepackage{nosuch}\n\\begin{document}\n\\cite{a,b}\n\\bibliography{refs}\n\\end{document}\n",
    );
    write(
        "refs.bib",
        "@misc{a, title={A}, year={2020}}\n@misc{b, title={B}, year={2020}}\n",
    );
    let summary = || {
        let report = run_check(&CheckOptions {
            cwd: dir.to_str().unwrap().into(),
            checks: Some(vec!["references".into()]),
            offline: true,
            no_cache: true,
            ..CheckOptions::default()
        })
        .unwrap();
        report.checks[0].summary.clone().unwrap_or_default()
    };
    // Stopped before the first citation: the .aux has none.
    write("main.aux", "\\relax\n");
    assert!(
        summary().contains("2 references not checked"),
        "{}",
        summary()
    );
    // Stopped half way: the .aux lists only the first one.
    write("main.aux", "\\citation{a}\n");
    write(
        "main.log",
        "!  ==> Fatal error occurred, no output PDF file produced!\n",
    );
    assert!(
        summary().contains("2 references not checked"),
        "{}",
        summary()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
