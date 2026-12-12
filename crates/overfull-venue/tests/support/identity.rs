//! Runs one `identity-fuzz` case; shared by the example and the golden test.

use overfull_pdf::PdfFacts;
use overfull_venue::{
    ImageFile, TexFile, VenueContext, VenueProfile, figure_filename_problems,
    git_identity_problems, image_metadata_problems, pdf_path_problems, pdfauthor_source_problems,
    style_file_problems, venue_check,
};
use serde_json::{Value, json};

fn files(case: &Value) -> Vec<TexFile> {
    serde_json::from_value(case["files"].clone()).unwrap_or_default()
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
        pdfua: None,
        images: None,
    })
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn strings(case: &Value, key: &str) -> Option<Vec<String>> {
    case.get(key)
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value(v.clone()).unwrap_or_default())
}

pub fn run(case: &Value) -> Value {
    let tex = files(case);
    let facts = facts(case);
    let owners = strings(case, "owners");
    let names = strings(case, "names");
    let images: Option<Vec<ImageFile>> = case.get("images").filter(|v| !v.is_null()).map(|v| {
        v.as_array()
            .map(|a| {
                a.iter()
                    .map(|i| ImageFile {
                        path: i["path"].as_str().unwrap_or("").to_string(),
                        bytes: hex(i["hex"].as_str().unwrap_or("")),
                    })
                    .collect()
            })
            .unwrap_or_default()
    });
    let ctx = VenueContext {
        facts: facts.as_ref(),
        aux: case["aux"].as_str(),
        tex_files: case
            .get("files")
            .filter(|f| !f.is_null())
            .map(|_| tex.as_slice()),
        repo_owners: owners.as_deref(),
        git_user_names: names.as_deref(),
        images: images.as_deref(),
        ..VenueContext::default()
    };
    match case["op"].as_str() {
        Some("pdfpath") => json!(pdf_path_problems(&ctx)),
        Some("git") => json!(git_identity_problems(&ctx)),
        Some("pdfauthor") => json!(pdfauthor_source_problems(&tex)),
        Some("figname") => json!(figure_filename_problems(&ctx)),
        Some("image") => json!(image_metadata_problems(&ctx)),
        Some("stylefile") => {
            let profile: VenueProfile = serde_json::from_value(case["profile"].clone()).unwrap();
            json!(style_file_problems(&profile, &tex))
        }
        Some("venuecheck") => {
            let profile: VenueProfile = serde_json::from_value(case["profile"].clone()).unwrap();
            json!(venue_check(&profile, &ctx, case["now"].as_f64().unwrap()))
        }
        other => panic!("unknown op {other:?}"),
    }
}
