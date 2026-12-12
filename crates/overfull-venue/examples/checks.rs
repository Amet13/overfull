//! `checks < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/checks-fuzz.mjs`: `{"op":"color","files":[…],"allow":[…]}`,
//! `{"op":"placeholder","files":[…],"pages":[{"number":1,"text":…}],"allow":[…]}`,
//! `{"op":"aux","aux":…}` and `{"op":"mainend","pages":[…],"aux":…}`.
use overfull_model::{Problem, Severity};
use overfull_pdf::{PdfFacts, PdfPage};
use overfull_venue::{
    Bbl, ChecklistSpec, RequiredSection, ReviewRound, TexFile, VenueContext, VenueProfile,
    anonymity_link_problems, anonymity_problems, arxiv_problems, checklist_problems,
    disclosure_problems, draft_leftover_problems, figure_alt_source_problems, infer_main_text_end,
    is_review_round_file, layout_problems, leftover_color_problems, margin_problems,
    page_limit_problems, page_limit_text, paper_size_problems, parse_aux_labels,
    past_edition_limits, placeholder_text_problems, required_section_problems, review_record_paths,
    review_record_problems, round_names_reviewers, stale_profile_problems,
};
use serde_json::{Value, json};
use std::io::Read;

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

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
