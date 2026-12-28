#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

#[test]
fn a_folder_argument_checks_the_project_there() {
    let root = std::env::temp_dir().join(format!("overfull-folder-{}", std::process::id()));
    let paper = root.join("paper");
    std::fs::create_dir_all(&paper).unwrap();
    std::fs::write(
        paper.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nTODO\n\\end{document}\n",
    )
    .unwrap();
    let run = |cwd: &std::path::Path, args: &[&str]| -> Output {
        Command::new(env!("CARGO_BIN_EXE_overfull"))
            .args(["check", "--offline", "--json"])
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap()
    };
    let inside = run(&paper, &[]);
    for (cwd, folder) in [(&paper, "."), (&root, "paper/")] {
        let out = run(cwd, &[folder]);
        assert_eq!(out.status.code(), inside.status.code(), "{folder}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&inside.stdout),
            "{folder}"
        );
    }
    std::fs::remove_dir_all(&root).unwrap();
}
