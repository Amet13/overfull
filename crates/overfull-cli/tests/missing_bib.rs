//! A cited key that the `.bbl` typeset is not reported when a `.bib` file cannot be read.

use overfull_cli::check::{CheckOptions, run_check};

#[test]
fn keys_from_a_missing_bib_file_are_not_reported() {
    let dir = std::env::temp_dir().join(format!("overfull-missing-bib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write(
        "main.tex",
        "\\documentclass{article}\n\\begin{document}\n\\cite{here,shared,nobody}\n\\bibliography{shared,refs}\n\\end{document}\n",
    );
    write(
        "overfull.yml",
        "main: main.tex\nbib: [shared.bib, refs.bib]\n",
    );
    write("refs.bib", "@misc{here, title={A}, year={2020}}\n");
    write(
        "main.aux",
        "\\citation{here}\n\\citation{shared}\n\\citation{nobody}\n\\bibdata{shared,refs}\n",
    );
    write(
        "main.bbl",
        "\\begin{thebibliography}{2}\n\\bibitem{here}\nA.\n\\bibitem{shared}\nB.\n\\end{thebibliography}\n",
    );
    let report = run_check(&CheckOptions {
        cwd: dir.to_str().unwrap().into(),
        checks: Some(vec!["references".into()]),
        offline: true,
        no_cache: true,
        ..CheckOptions::default()
    })
    .unwrap();
    let messages: Vec<&str> = report
        .checks
        .iter()
        .flat_map(|c| &c.problems)
        .filter(|p| p.rule == "citation-key-missing" || p.rule == "bib-file-missing")
        .map(|p| p.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "`nobody` is cited but not defined in any .bib file",
            "Bibliography file not found: shared.bib"
        ]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
