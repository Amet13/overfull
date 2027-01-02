//! The leftover, aux and main-end checks must equal the TypeScript
//! (`tests/golden/venue-checks/cases.json`, captured by `scripts/checks-fuzz.mjs --capture`).

use overfull_model::{Problem, Severity};
use overfull_pdf::{PdfFacts, PdfInfo, PdfPage, PdfXmp};
use overfull_venue::{
    Bbl, ChecklistSpec, ProfileRef, RequiredSection, ReviewRound, TexFile, VenueContext,
    VenueProfile, anonymity_link_problems, anonymity_problems, arxiv_problems, checklist_problems,
    disclosure_problems, draft_leftover_problems, figure_alt_source_problems, infer_main_text_end,
    is_review_round_file, layout_problems, leftover_color_problems, margin_problems,
    page_limit_problems, page_limit_text, paper_size_problems, parse_aux_labels,
    past_edition_limits, placeholder_text_problems, required_section_problems, resolve_profile,
    review_record_paths, review_record_problems, round_names_reviewers, stale_profile_problems,
    venue_check, venue_profile_data,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn files(case: &Value) -> Vec<TexFile> {
    serde_json::from_value(case["files"].clone()).unwrap_or_default()
}

fn allow(case: &Value) -> Vec<String> {
    serde_json::from_value(case["allow"].clone()).unwrap_or_default()
}

fn pages(case: &Value) -> Vec<PdfPage> {
    case["pages"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|p| PdfPage {
                    number: u32::try_from(p["number"].as_u64().unwrap_or(0)).unwrap_or(0),
                    text: p["text"].as_str().unwrap_or("").to_string(),
                    width_mm: 0.0,
                    height_mm: 0.0,
                    text_box: None,
                    text_edges: None,
                    small_text: None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn facts(case: &Value) -> Option<PdfFacts> {
    let f = case.get("facts").filter(|f| !f.is_null())?;
    Some(PdfFacts {
        page_count: u32::try_from(f["pageCount"].as_u64().unwrap_or(0)).unwrap_or(0),
        pages: serde_json::from_value(f["pages"].clone()).unwrap_or_default(),
        info: serde_json::from_value(f["info"].clone()).unwrap_or_default(),
        xmp: serde_json::from_value(f["xmp"].clone()).unwrap_or_default(),
        language: None,
        title: None,
        tagged: false,
        has_struct_tree: false,
        display_doc_title: None,
        figures: Vec::new(),
        fonts: None,
        images: None,
        pdfua: None,
    })
}

#[allow(clippy::too_many_lines)]
fn run(case: &Value) -> Value {
    match case["op"].as_str() {
        Some("color") => json!(leftover_color_problems(&files(case), &allow(case))),
        Some("placeholder") => json!(placeholder_text_problems(
            &files(case),
            &pages(case),
            &allow(case)
        )),
        Some("aux") => json!(
            parse_aux_labels(case["aux"].as_str().unwrap_or(""))
                .into_iter()
                .map(|(name, label)| json!({ "name": name, "label": label }))
                .collect::<Vec<_>>()
        ),
        Some("mainend") => json!(infer_main_text_end(
            &pages(case),
            case["aux"].as_str().unwrap_or("")
        )),
        Some(op @ ("pagelimit" | "pagetext" | "papersize" | "margins")) => {
            let profile: VenueProfile = serde_json::from_value(case["profile"].clone()).unwrap();
            let facts = facts(case);
            let ctx = VenueContext {
                facts: facts.as_ref(),
                aux: case["aux"].as_str(),
                ..VenueContext::default()
            };
            match op {
                "pagelimit" => json!(page_limit_problems(&profile, &ctx)),
                "pagetext" => json!(page_limit_text(&profile, &ctx)),
                "papersize" => json!(paper_size_problems(&profile, &ctx)),
                _ => json!(margin_problems(&profile, &ctx)),
            }
        }
        Some(op @ ("draft" | "disclosure")) => {
            let files = files(case);
            let facts = facts(case);
            let ctx = VenueContext {
                facts: facts.as_ref(),
                tex_files: case
                    .get("files")
                    .filter(|f| !f.is_null())
                    .map(|_| files.as_slice()),
                ..VenueContext::default()
            };
            if op == "draft" {
                let profile: VenueProfile =
                    serde_json::from_value(case["profile"].clone()).unwrap();
                json!(draft_leftover_problems(&profile, &ctx))
            } else {
                let level = serde_json::from_value(case["level"].clone()).ok();
                json!(disclosure_problems(level, &ctx))
            }
        }
        Some("arxiv") => {
            let tex_files = files(case);
            let paths: Option<Vec<String>> = serde_json::from_value(case["paths"].clone()).ok();
            let bbl = case.get("bbl").filter(|b| !b.is_null()).map(|b| Bbl {
                path: b["path"].as_str().unwrap_or(""),
                text: b["text"].as_str().unwrap_or(""),
            });
            let ctx = VenueContext {
                tex_files: case
                    .get("files")
                    .filter(|f| !f.is_null())
                    .map(|_| tex_files.as_slice()),
                files: paths.as_deref(),
                main: case["main"].as_str(),
                log: case["log"].as_str(),
                bbl,
                ..VenueContext::default()
            };
            json!(arxiv_problems(&ctx))
        }
        Some("figalt") => {
            let severity =
                serde_json::from_value(case["severity"].clone()).unwrap_or(Severity::Warning);
            json!(figure_alt_source_problems(&files(case), severity))
        }
        Some("links") => {
            let files = files(case);
            let facts = facts(case);
            let owners: Vec<String> =
                serde_json::from_value(case["owners"].clone()).unwrap_or_default();
            let ctx = VenueContext {
                facts: facts.as_ref(),
                tex_files: case
                    .get("files")
                    .filter(|f| !f.is_null())
                    .map(|_| files.as_slice()),
                repo_owners: case
                    .get("owners")
                    .filter(|f| !f.is_null())
                    .map(|_| owners.as_slice()),
                ..VenueContext::default()
            };
            json!(anonymity_link_problems(&ctx))
        }
        Some("layout") => {
            let files = files(case);
            let profile: VenueProfile = serde_json::from_value(case["profile"].clone()).unwrap();
            let ctx = VenueContext {
                tex_files: case
                    .get("files")
                    .filter(|f| !f.is_null())
                    .map(|_| files.as_slice()),
                main: case["main"].as_str(),
                ..VenueContext::default()
            };
            json!(layout_problems(&profile, &ctx))
        }
        Some("anonymity") => {
            let files = files(case);
            let facts = facts(case);
            let ctx = VenueContext {
                facts: facts.as_ref(),
                tex_files: case
                    .get("files")
                    .filter(|f| !f.is_null())
                    .map(|_| files.as_slice()),
                ..VenueContext::default()
            };
            let profile: Option<VenueProfile> = case
                .get("profile")
                .filter(|p| !p.is_null())
                .map(|p| serde_json::from_value(p.clone()).unwrap());
            json!(anonymity_problems(&ctx, profile.as_ref()))
        }
        Some(op @ ("sections" | "checklist")) => {
            let files = files(case);
            let facts = facts(case);
            let ctx = VenueContext {
                facts: facts.as_ref(),
                tex_files: case
                    .get("files")
                    .filter(|f| !f.is_null())
                    .map(|_| files.as_slice()),
                ..VenueContext::default()
            };
            if op == "sections" {
                let sections: Option<Vec<RequiredSection>> =
                    serde_json::from_value(case["sections"].clone()).ok();
                json!(required_section_problems(sections.as_deref(), &ctx))
            } else {
                let spec: Option<ChecklistSpec> = serde_json::from_value(case["spec"].clone()).ok();
                json!(checklist_problems(spec.as_ref(), &ctx))
            }
        }
        Some("reviews") => {
            let profile: VenueProfile = serde_json::from_value(case["profile"].clone()).unwrap();
            let paths: Vec<String> = serde_json::from_value(case["paths"].clone()).unwrap();
            let rounds: Vec<ReviewRound> =
                serde_json::from_value(case["rounds"].clone()).unwrap_or_default();
            let ctx = VenueContext {
                files: Some(&paths),
                review_rounds: Some(&rounds),
                ..VenueContext::default()
            };
            json!(review_record_problems(&profile, &ctx))
        }
        Some("stale") => {
            let profile: VenueProfile = serde_json::from_value(case["profile"].clone()).unwrap();
            json!(stale_profile_problems(
                &profile,
                case["now"].as_f64().unwrap()
            ))
        }
        Some("pastedition") => {
            let profile: VenueProfile = serde_json::from_value(case["profile"].clone()).unwrap();
            let problems: Vec<Problem> =
                serde_json::from_value(case["problems"].clone()).unwrap_or_default();
            json!(past_edition_limits(
                &profile,
                case["now"].as_f64().unwrap(),
                problems
            ))
        }
        Some("roundtext") => json!(round_names_reviewers(case["text"].as_str().unwrap_or(""))),
        Some("roundfile") => json!(is_review_round_file(case["path"].as_str().unwrap_or(""))),
        Some("reviewpaths") => {
            let paths: Vec<String> = serde_json::from_value(case["paths"].clone()).unwrap();
            json!(review_record_paths(&paths))
        }
        other => panic!("unknown op {other:?}"),
    }
}

#[test]
fn the_captured_cases_agree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden/venue-checks/cases.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 750);
    for case in cases {
        assert_eq!(run(&case["input"]), case["output"], "{}", case["input"]);
    }
}

fn page_facts(count: u32, widths: &[f64]) -> PdfFacts {
    let pages = widths
        .iter()
        .enumerate()
        .map(|(i, w)| PdfPage {
            number: u32::try_from(i + 1).unwrap(),
            text: String::new(),
            width_mm: *w,
            height_mm: 297.0,
            text_box: None,
            text_edges: None,
            small_text: None,
        })
        .collect();
    facts_with(count, pages)
}

fn facts_with(count: u32, pages: Vec<PdfPage>) -> PdfFacts {
    PdfFacts {
        page_count: count,
        pages,
        info: PdfInfo::default(),
        xmp: PdfXmp::default(),
        language: None,
        title: None,
        tagged: false,
        has_struct_tree: false,
        display_doc_title: None,
        figures: Vec::new(),
        fonts: None,
        images: None,
        pdfua: None,
    }
}

fn profile(json: &Value) -> VenueProfile {
    let mut value = json!({ "id": "x", "name": "Test", "description": "" });
    value
        .as_object_mut()
        .unwrap()
        .extend(json.as_object().unwrap().clone());
    serde_json::from_value(value).unwrap()
}

#[test]
fn the_page_limit_counts_to_the_end_label() {
    let p = profile(&json!({ "pageLimit": { "max": 8, "endLabel": "end" } }));
    let facts = page_facts(12, &[210.0; 12]);
    let aux = "\\newlabel{end}{{1}{10}{}{}{}}\n\\newlabel{fig:late}{{5}{11}{}{}{}}";
    let ctx = VenueContext {
        facts: Some(&facts),
        aux: Some(aux),
        ..VenueContext::default()
    };
    let found = page_limit_problems(&p, &ctx);
    let rules: Vec<_> = found.iter().map(|p| p.rule.as_str()).collect();
    assert_eq!(rules, ["page-limit-exceeded", "float-after-main-end"]);
    assert_eq!(
        found[0].message,
        "The main text is 10 pages; the limit is 8 (12 pages in total)"
    );
    assert_eq!(
        page_limit_text(&p, &ctx).as_deref(),
        Some("main text 10 pages, limit 8 (12 in total)")
    );
}

#[test]
fn without_a_pdf_the_limit_is_unchecked() {
    let p = profile(&json!({ "pageLimit": { "max": 9 } }));
    let found = page_limit_problems(&p, &VenueContext::default());
    assert_eq!(found[0].rule, "page-limit-unchecked");
}

#[test]
fn a_letter_page_for_an_a4_venue_is_named() {
    let p = profile(&json!({ "paper": "a4" }));
    let mut facts = page_facts(2, &[210.0, 215.9]);
    facts.pages[1].height_mm = 279.4;
    let ctx = VenueContext {
        facts: Some(&facts),
        aux: None,
        ..VenueContext::default()
    };
    let found = paper_size_problems(&p, &ctx);
    assert_eq!(
        found[0].message,
        "Page 2 is US Letter (8.5 × 11 in), venue expects A4 (210 × 297 mm)"
    );
}

#[test]
fn text_past_the_block_is_reported_with_its_edge() {
    let p = profile(&json!({ "textBlock": { "widthMm": 100, "leftMm": 20 } }));
    let mut page = facts_with(1, Vec::new()).pages;
    page.push(PdfPage {
        number: 1,
        text: String::new(),
        width_mm: 210.0,
        height_mm: 297.0,
        text_box: Some(overfull_pdf::TextBox {
            left_mm: 20.0,
            right_mm: 125.7,
            top_mm: 10.0,
            bottom_mm: 200.0,
        }),
        text_edges: None,
        small_text: None,
    });
    let facts = facts_with(1, page);
    let ctx = VenueContext {
        facts: Some(&facts),
        aux: None,
        ..VenueContext::default()
    };
    let found = margin_problems(&p, &ctx);
    assert_eq!(
        found[0].message,
        "Text on page 1 reaches 5.7 mm into the right margin (text block 100 mm wide for Test)"
    );
}

fn tex(content: &str) -> Vec<TexFile> {
    vec![TexFile {
        path: "main.tex".into(),
        content: content.into(),
    }]
}

#[test]
fn comments_and_allowed_macros_are_not_reported() {
    let src = tex("% TODO later\n\\todo{x}\nLorem ipsum\n");
    assert_eq!(placeholder_text_problems(&src, &[], &[]).len(), 2);
    let allow = vec!["\\todo".to_string()];
    let left = placeholder_text_problems(&src, &[], &allow);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].location.as_ref().and_then(|l| l.line), Some(3));
}

#[test]
fn colors_are_reported_with_their_line() {
    let src = tex("a\n\\textcolor{red}{b}\n\\textcolor{darkred}{c}\n\\hl{d}\n");
    let found = leftover_color_problems(&src, &[]);
    let lines: Vec<_> = found
        .iter()
        .map(|p| p.location.as_ref().unwrap().line)
        .collect();
    assert_eq!(lines, [Some(2), Some(4)]);
}

#[test]
fn the_main_text_ends_before_a_references_page() {
    let page = |number: u32, text: &str| PdfPage {
        number,
        text: text.into(),
        width_mm: 0.0,
        height_mm: 0.0,
        text_box: None,
        text_edges: None,
        small_text: None,
    };
    let pages = [
        page(1, "Intro"),
        page(2, "Body"),
        page(3, "References\n[1] x"),
    ];
    let end = infer_main_text_end(&pages, "").unwrap();
    assert_eq!(
        (end.page, end.heading_page, end.heading.as_str()),
        (2, 3, "References")
    );
}

#[test]
fn a_round_file_over_the_size_cap_is_not_read() {
    let body = |pad: usize| {
        format!(
            "{{\"items\":[{{\"author\":\"R\",\"pad\":\"{}\"}}]}}",
            "x".repeat(pad)
        )
    };
    assert!(round_names_reviewers(&body(1024)));
    assert!(!round_names_reviewers(&body(2 * 1024 * 1024)));
}

#[test]
fn marker_definitions_are_not_leftovers() {
    let src = tex("\\newcommand{\\TODO}[1]{{\\color{blue}[\\textbf{TODO:}~#1]}}\n\\TODO{fix}\n");
    let marks = placeholder_text_problems(&src, &[], &[]);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].location.as_ref().and_then(|l| l.line), Some(2));
}

#[test]
fn color_alone_never_blocks_an_arxiv_upload() {
    let src = tex("\\textcolor{red}{kept on purpose}\n\\todo{not kept}\n");
    let ctx = VenueContext {
        tex_files: Some(&src),
        ..VenueContext::default()
    };
    let severities = |leftovers: Option<&str>| {
        let profile: VenueProfile =
            serde_json::from_value(json!({"id": "arxiv", "name": "arXiv", "description": "",
                   "arxiv": true, "leftovers": leftovers}))
            .unwrap();
        let find = |rule: &str| {
            let result = venue_check(&profile, &ctx, 0.0);
            result
                .problems
                .into_iter()
                .find(|p| p.rule == rule)
                .map(|p| p.severity)
        };
        (find("leftover-color"), find("placeholder-text"))
    };
    let (warning, error) = (Some(Severity::Warning), Some(Severity::Error));
    assert_eq!(severities(None), (warning, error));
    assert_eq!(severities(Some("error")), (error, error));
    assert_eq!(severities(Some("off")), (None, None));
}

fn sources(list: &[(&str, &str)]) -> Vec<TexFile> {
    list.iter()
        .map(|(path, content)| TexFile {
            path: (*path).into(),
            content: (*content).into(),
        })
        .collect()
}

#[test]
fn a_style_file_nothing_loads_is_not_the_paper() {
    let profile = resolve_profile(ProfileRef::Name("neurips-2026"), venue_profile_data()).unwrap();
    let rules = |main: &str| {
        let files = sources(&[
            ("main.tex", main),
            ("old.sty", "\\setlength{\\textheight}{10in}\n"),
        ]);
        let ctx = VenueContext {
            tex_files: Some(&files),
            main: Some("main.tex"),
            ..VenueContext::default()
        };
        venue_check(&profile, &ctx, 0.0)
            .problems
            .iter()
            .filter(|p| p.rule == "layout-tampering")
            .count()
    };
    assert_eq!(
        rules("\\documentclass{article}\n\\bibliographystyle{old}\n"),
        0
    );
    assert_eq!(rules("\\usepackage[final]{amsmath, old}\n"), 1);
    assert_eq!(rules("\\input{old.sty}\n"), 1);
    assert_eq!(rules("\\usepackage{\\venuestyle}\n"), 1);
}
