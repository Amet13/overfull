//! Embeds the `templates/` folder of the repository in the binary: a table of
//! `(path, bytes)` and one of `(path, symlink target)` in `$OUT_DIR/templates.rs`.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

fn walk(
    root: &Path,
    dir: &Path,
    files: &mut Vec<(String, PathBuf)>,
    links: &mut Vec<(String, String)>,
) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for e in entries {
        let path = e.path();
        let rel = path
            .strip_prefix(root)
            .expect("under root")
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_symlink() {
            if let Ok(t) = fs::read_link(&path) {
                links.push((rel, t.to_string_lossy().replace('\\', "/")));
            }
        } else if kind.is_dir() {
            walk(root, &path, files, links);
        } else if kind.is_file() {
            files.push((rel, path));
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let root = manifest.join("..").join("..").join("templates");
    println!("cargo:rerun-if-changed={}", root.display());
    println!("cargo:rerun-if-changed=build.rs");
    let (mut files, mut links) = (Vec::new(), Vec::new());
    walk(&root, &root, &mut files, &mut links);
    let mut out = String::from("pub static TEMPLATE_FILES: &[(&str, &[u8])] = &[\n");
    for (rel, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let abs = fs::canonicalize(path).expect("template file");
        let _ = writeln!(
            out,
            "    ({rel:?}, include_bytes!({:?})),",
            abs.to_string_lossy()
        );
    }
    out.push_str("];\npub static TEMPLATE_LINKS: &[(&str, &str)] = &[\n");
    for (rel, target) in &links {
        let _ = writeln!(out, "    ({rel:?}, {target:?}),");
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var_os("OUT_DIR").expect("out dir")).join("templates.rs");
    fs::write(dest, out).expect("write templates.rs");
}
