//! The name validators of `safety.ts` (`safeJobname`, `safeRelPath`, `safeImage`): names that
//! reach latexmk or `docker run` must be plain, so nothing is read as an option or a shell word.

use crate::io::CliError;
use regex::Regex;
use std::sync::LazyLock;

fn is_safe_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-')
}

fn check_name(value: &str, what: &str, allow_slash: bool) -> Result<String, CliError> {
    let ok = !value.is_empty()
        && value.chars().all(is_safe_char)
        && !value.starts_with('-')
        && !value.starts_with('/')
        && (allow_slash || !value.contains('/'))
        && !value.split('/').any(|s| s == ".." || s.starts_with('-'));
    if ok {
        return Ok(value.to_string());
    }
    Err(CliError::Usage(format!(
        "Unsafe {what} \"{value}\": use only letters, digits, \".\", \"_\", \"-\"{}, no leading \"-\" and no \"..\" (latexmk passes it to a shell).",
        if allow_slash { " and \"/\"" } else { "" }
    )))
}

/// A jobname: a plain file name, no directories.
pub fn safe_jobname(value: &str) -> Result<String, CliError> {
    check_name(value, "jobname", false)
}

/// A project-relative main file or output directory (may contain `/`; `\` becomes `/`).
pub fn safe_rel_path(value: &str, what: &str) -> Result<String, CliError> {
    check_name(&value.replace('\\', "/"), what, true)
}

static IMAGE_REF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:[a-zA-Z0-9](?:[a-zA-Z0-9.-]*[a-zA-Z0-9])?(?::[0-9]+)?/)?",
        r"[a-z0-9]+(?:(?:[._]|__|-+)[a-z0-9]+)*",
        r"(?:/[a-z0-9]+(?:(?:[._]|__|-+)[a-z0-9]+)*)*",
        r"(?::[A-Za-z0-9_][A-Za-z0-9_.-]{0,127})?",
        r"(?:@sha256:[a-f0-9]{64})?$"
    ))
    .expect("image regex")
});

/// A Docker image reference, refusing anything that could be read as a `docker run` option.
pub fn safe_image(value: &str, wher: &str) -> Result<String, CliError> {
    if value.starts_with('-') || !IMAGE_REF.is_match(value) {
        return Err(CliError::Usage(format!(
            "Invalid Docker image \"{value}\" ({wher}). Use a reference like ghcr.io/owner/name:tag."
        )));
    }
    Ok(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(safe_jobname("main-1.x").unwrap(), "main-1.x");
        assert!(safe_jobname("a/b").is_err());
        assert!(safe_jobname("-x").is_err());
        assert_eq!(
            safe_rel_path("sub\\main.tex", "main file").unwrap(),
            "sub/main.tex"
        );
        assert_eq!(
            safe_rel_path("../x", "output directory"),
            Err(CliError::Usage("Unsafe output directory \"../x\": use only letters, digits, \".\", \"_\", \"-\" and \"/\", no leading \"-\" and no \"..\" (latexmk passes it to a shell).".into()))
        );
        assert!(safe_image("ghcr.io/amet13/overfull:4-slim", "x").is_ok());
        assert!(safe_image("--rm", "x").is_err());
    }
}
