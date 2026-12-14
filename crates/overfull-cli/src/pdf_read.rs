//! `pdf.ts`: facts for a PDF file, with fonts and images from `pdffonts` and `pdfimages` when
//! poppler is installed (or, with `docker`, from the Overfull image).

use crate::jspath::relative;
use crate::tools::{Env, RunOptions, WhichOptions, docker_tool_args, run, which};
use crate::verapdf::DockerTools;
use overfull_pdf::{PdfFacts, extract_pdf_facts, parse_pdffonts, parse_pdfimages};

/// Facts for the PDF at `path`. Errors with the extractor's message when it cannot be read.
pub fn read_pdf_facts(
    path: &str,
    env: &Env,
    docker: Option<&DockerTools>,
) -> Result<PdfFacts, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut facts = extract_pdf_facts(&data).map_err(|e| e.0)?;
    // The absolute path from `which`, never the bare name (Windows would look in the current
    // directory, the project, first).
    let opts = WhichOptions::default();
    if let Some(pdffonts) = which("pdffonts", env, opts) {
        let r = run(
            &pdffonts,
            &[path.to_string()],
            RunOptions {
                timeout_ms: Some(30_000),
                ..RunOptions::default()
            },
        );
        if r.code == 0 {
            facts.fonts = Some(parse_pdffonts(&r.stdout));
        }
        if let Some(pdfimages) = which("pdfimages", env, opts) {
            let im = run(
                &pdfimages,
                &["-list".to_string(), path.to_string()],
                RunOptions {
                    timeout_ms: Some(30_000),
                    ..RunOptions::default()
                },
            );
            if im.code == 0 {
                facts.images = Some(parse_pdfimages(&im.stdout));
            }
        }
    } else if let Some(d) = docker
        && let Some(docker_bin) = which("docker", env, opts)
    {
        let rel = format!("./{}", relative(&d.root, path));
        let r = run(
            &docker_bin,
            &docker_tool_args(&d.image, &d.root, "pdffonts", std::slice::from_ref(&rel)),
            RunOptions {
                timeout_ms: Some(60_000),
                ..RunOptions::default()
            },
        );
        if r.code == 0 {
            facts.fonts = Some(parse_pdffonts(&r.stdout));
        }
        let im = run(
            &docker_bin,
            &docker_tool_args(&d.image, &d.root, "pdfimages", &["-list".to_string(), rel]),
            RunOptions {
                timeout_ms: Some(60_000),
                ..RunOptions::default()
            },
        );
        if im.code == 0 {
            facts.images = Some(parse_pdfimages(&im.stdout));
        }
    }
    Ok(facts)
}
