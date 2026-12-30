//! Which file is taken for the paper when nothing names it.

use std::fs;

use overfull_cli::project::detect_main;

fn detect(files: &[(&str, &str)]) -> Option<String> {
    let dir = std::env::temp_dir().join(format!(
        "overfull-main-{}-{}",
        std::process::id(),
        files.len()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a folder");
    for (name, text) in files {
        fs::write(dir.join(name), text).expect("a file");
    }
    let found = detect_main(dir.to_str().expect("utf-8"), &[".".into()]);
    fs::remove_dir_all(&dir).expect("removed");
    found.main
}

#[test]
fn a_main_tex_that_is_only_a_part_gives_way_to_the_document() {
    let part = ("main.tex", "\\section{A}\n");
    let paper = ("paper.tex", "\\documentclass{article}\n\\input{main}\n");
    assert_eq!(detect(&[part, paper]).as_deref(), Some("paper.tex"));
    assert_eq!(detect(&[part]).as_deref(), Some("main.tex"));
    let unrelated = ("notes.tex", "\\documentclass{article}\n% \\input{main}\n");
    assert_eq!(detect(&[part, unrelated]).as_deref(), Some("main.tex"));
}
