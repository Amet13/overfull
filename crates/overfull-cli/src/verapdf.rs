//! `verapdf.ts`: running veraPDF, locally or in the Overfull image, and parsing its report.

use crate::jspath::relative;
use crate::tools::{
    Env, RunOptions, RunResult, WhichOptions, docker_tool_args, quote_windows_arg, run, which,
};
use overfull_pdf::{VeraPdfResult, parse_vera_pdf_report};

/// Runs a tool inside the Overfull image, with the project root mounted at /work.
#[derive(Debug, Clone)]
pub struct DockerTools {
    pub image: String,
    pub root: String,
}

/// veraPDF flavour for the PDF/UA part a file claims: 1 gives ua1; 2 or none gives ua2.
#[must_use]
pub fn verapdf_flavour(pdfua_part: Option<u32>) -> &'static str {
    if pdfua_part == Some(1) { "ua1" } else { "ua2" }
}

fn failed(error: String) -> VeraPdfResult {
    VeraPdfResult {
        compliant: false,
        profile: None,
        statement: None,
        passed_rules: None,
        failed_rules: None,
        failed_checks: None,
        failures: Vec::new(),
        error: Some(error),
    }
}

fn attempt(
    flavour: &str,
    pdf: &str,
    env: &Env,
    local: Option<&str>,
    docker: Option<&DockerTools>,
) -> VeraPdfResult {
    let args: Vec<String> = ["--flavour", flavour, "--format", "json"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let r: RunResult = if let Some(local) = local {
        if cfg!(windows) {
            // veraPDF is a .bat wrapper there, which needs a shell; the arguments are fixed
            // apart from the (quoted) PDF path.
            let mut all = args.clone();
            all.push(pdf.to_string());
            let quoted: Result<Vec<String>, String> =
                all.iter().map(|a| quote_windows_arg(a)).collect();
            match quoted {
                Ok(q) => run(
                    local,
                    &q,
                    RunOptions {
                        timeout_ms: Some(180_000),
                        shell: true,
                        ..RunOptions::default()
                    },
                ),
                Err(e) => return failed(e),
            }
        } else {
            let mut all = args.clone();
            all.push(if pdf.starts_with('-') {
                format!("./{pdf}")
            } else {
                pdf.to_string()
            });
            run(
                local,
                &all,
                RunOptions {
                    timeout_ms: Some(180_000),
                    ..RunOptions::default()
                },
            )
        }
    } else {
        let Some(d) = docker else {
            return failed("veraPDF is not available".into());
        };
        let rel = format!("./{}", relative(&d.root, pdf));
        let mut all = args.clone();
        all.push(rel);
        let docker_bin =
            which("docker", env, WhichOptions::default()).unwrap_or_else(|| "docker".into());
        let r = run(
            &docker_bin,
            &docker_tool_args(&d.image, &d.root, "verapdf", &all),
            RunOptions {
                timeout_ms: Some(300_000),
                ..RunOptions::default()
            },
        );
        if r.code == 125 {
            let last = crate::text::js_trim(&r.stderr)
                .rsplit('\n')
                .next()
                .unwrap_or("");
            return failed(format!("docker could not run {}: {last}", d.image));
        }
        r
    };
    if let Some(e) = r.error {
        return failed(e);
    }
    parse_vera_pdf_report(if r.stdout.is_empty() {
        &r.stderr
    } else {
        &r.stdout
    })
}

/// Runs veraPDF and parses its JSON report. The flavour follows the PDF's own `pdfuaid:part`
/// claim. Uses a local veraPDF, else the Overfull image when `docker` is given; `None` when
/// neither is available.
#[must_use]
pub fn run_vera_pdf(
    pdf: &str,
    env: &Env,
    pdfua_part: Option<u32>,
    docker: Option<&DockerTools>,
) -> Option<VeraPdfResult> {
    let local = which(
        "verapdf",
        env,
        WhichOptions {
            platform: None,
            allow_batch: true,
        },
    );
    if local.is_none() && docker.is_none() {
        return None;
    }
    let first = attempt(
        verapdf_flavour(pdfua_part),
        pdf,
        env,
        local.as_deref(),
        docker,
    );
    if first.error.is_none() || pdfua_part.is_some() {
        return Some(first);
    }
    // No claim and UA-2 could not run (e.g. a PDF older than 2.0): try UA-1.
    let ua1 = attempt("ua1", pdf, env, local.as_deref(), docker);
    Some(if ua1.error.is_some() { first } else { ua1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flavour_follows_the_claim() {
        assert_eq!(verapdf_flavour(Some(1)), "ua1");
        assert_eq!(verapdf_flavour(Some(2)), "ua2");
        assert_eq!(verapdf_flavour(None), "ua2");
    }

    #[test]
    fn nothing_available_is_none() {
        let env: Env = [("PATH".to_string(), "/nonexistent".to_string())].into();
        assert!(run_vera_pdf("a.pdf", &env, None, None).is_none());
    }
}
