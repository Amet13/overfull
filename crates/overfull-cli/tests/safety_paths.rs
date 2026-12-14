use overfull_cli::CliError;
use overfull_cli::git_remote::{git_remote_owners, git_user_names, remote_owner};
use overfull_cli::safety_paths::*;
use std::fs;

fn tmp(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("overfull-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::canonicalize(&d).unwrap().to_string_lossy().into_owned()
}

fn msg(e: CliError) -> String {
    match e {
        CliError::Usage(m) | CliError::Internal(m) => m,
    }
}

#[test]
fn inside_root_refuses_outside_paths() {
    let root = tmp("inside");
    assert_eq!(
        inside_root(&root, "a/b.tex", "Main").unwrap(),
        format!("{root}/a/b.tex")
    );
    assert_eq!(inside_root(&root, ".", "Main").unwrap(), root);
    let err = msg(inside_root(&root, "../x", "Main file").unwrap_err());
    assert_eq!(
        err,
        format!(
            "Main file \"../x\" is outside the project directory ({root}). Overfull only reads and writes files inside the project."
        )
    );
    assert!(inside_root_or_none(&root, "/etc/passwd").is_none());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_leave_the_project() {
    let root = tmp("links");
    let outside = tmp("links-out");
    std::os::unix::fs::symlink(&outside, format!("{root}/leak")).unwrap();
    assert!(inside_root(&root, "leak", "Path").is_err());
    let e = msg(inside_root_for_write(&root, "leak/new.bib", "Output").unwrap_err());
    assert!(
        e.contains("leads outside the project through a symlink"),
        "{e}"
    );
    std::os::unix::fs::symlink(format!("{root}/nowhere"), format!("{root}/dangling")).unwrap();
    assert!(is_dangling_symlink(&format!("{root}/dangling")));
    assert!(!is_dangling_symlink(&format!("{root}/leak")));
    let e = msg(inside_root_for_write(&root, "dangling/x.bib", "Output").unwrap_err());
    assert!(
        e.ends_with(&format!(
            "Overfull only writes files inside the project directory ({root})."
        )),
        "{e}"
    );
    assert!(e.contains("goes through a dangling symlink"), "{e}");
    // A symlink as the report file itself is refused.
    std::os::unix::fs::symlink(format!("{outside}/f"), format!("{root}/report.sarif")).unwrap();
    let e = msg(report_target(&root, "report.sarif", "Report").unwrap_err());
    assert!(e.contains("is a symlink"), "{e}");
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(outside).unwrap();
}

#[test]
fn report_target_and_write() {
    let root = tmp("report");
    let t = report_target(&root, "out/r.json", "Report").unwrap();
    assert_eq!(
        t,
        ReportTarget {
            path: format!("{root}/out/r.json"),
            in_project: true
        }
    );
    write_report(&t, "{}\n").unwrap();
    assert_eq!(fs::read_to_string(&t.path).unwrap(), "{}\n");
    let elsewhere = report_target(&root, "/tmp/overfull-elsewhere.json", "Report").unwrap();
    assert!(!elsewhere.in_project);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn write_report_does_not_follow_a_new_symlink() {
    let root = tmp("nofollow");
    let t = ReportTarget {
        path: format!("{root}/r.json"),
        in_project: true,
    };
    std::os::unix::fs::symlink(format!("{root}/target"), &t.path).unwrap();
    fs::write(format!("{root}/target"), "keep").unwrap();
    let e = msg(write_report(&t, "x").unwrap_err());
    assert_eq!(
        e,
        format!("Report file \"{root}/r.json\" is a symlink; not written.")
    );
    assert_eq!(
        fs::read_to_string(format!("{root}/target")).unwrap(),
        "keep"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn remote_owner_reads_scp_and_urls() {
    let o = |u| remote_owner(u).map(|(h, o)| format!("{h}|{o}"));
    assert_eq!(
        o("git@GitHub.com:Amet13/overfull.git").as_deref(),
        Some("github.com|Amet13")
    );
    assert_eq!(
        o("https://gitlab.com/group/proj.git").as_deref(),
        Some("gitlab.com|group")
    );
    assert_eq!(o("C:/repos/x"), None);
    assert_eq!(o("https://github.com/"), None);
    assert_eq!(o("not a url"), None);
}

#[test]
fn git_config_owners_and_names() {
    let root = tmp("gitcfg");
    fs::create_dir_all(format!("{root}/.git")).unwrap();
    fs::create_dir_all(format!("{root}/sub/deeper")).unwrap();
    fs::write(
        format!("{root}/.git/config"),
        "[core]\n\tname = no\n[remote \"origin\"]\n\turl = git@github.com:Alice/p.git\n\tpushurl = \"https://www.gitlab.com/Bob/p\"\n[remote \"x\"]\n\turl = https://example.com/Eve/p\n[user]\r\n\tname = \"Dr. Who\"\r\n\tname = Dr. Who\n",
    )
    .unwrap();
    let deeper = format!("{root}/sub/deeper");
    assert_eq!(git_remote_owners(&deeper), vec!["Alice", "Bob"]);
    assert_eq!(git_user_names(&deeper), vec!["Dr. Who"]);
    fs::remove_dir_all(root).unwrap();
}
