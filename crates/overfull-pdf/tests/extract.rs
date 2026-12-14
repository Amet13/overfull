#![cfg(feature = "extract")]
//! Facts extracted from the PDF fixtures of the TypeScript tests. The differential run
//! against pdf.js is `scripts/pdf-extract-diff.mjs`; these are the values it agrees on.
use overfull_pdf::extract_pdf_facts;

fn facts(name: &str) -> overfull_pdf::PdfFacts {
    let path = format!(
        "{}/../../packages/core/test/fixtures/pdf/{name}.pdf",
        env!("CARGO_MANIFEST_DIR")
    );
    extract_pdf_facts(&std::fs::read(path).expect("fixture")).expect("facts")
}

#[test]
fn tagged_fixture() {
    let f = facts("tagged");
    assert_eq!(f.page_count, 1);
    assert!(f.tagged && f.has_struct_tree);
    assert_eq!(f.title.as_deref(), Some("Tagged Fixture"));
    assert_eq!(f.language.as_deref(), Some("en-US"));
    assert_eq!(f.pdfua, Some(2));
    assert_eq!(f.display_doc_title, Some(true));
    assert_eq!(f.figures.len(), 1);
    assert_eq!(
        f.figures[0].alt.as_deref(),
        Some("A grey placeholder image")
    );
    let p = &f.pages[0];
    assert_eq!((p.width_mm, p.height_mm), (215.9, 279.4));
    let b = p.text_box.as_ref().expect("text box");
    assert_eq!((b.left_mm, b.top_mm), (47.2, 56.2));
}

#[test]
fn untagged_fixture() {
    let f = facts("untagged");
    assert_eq!(f.page_count, 2);
    assert!(!f.tagged && !f.has_struct_tree);
    assert_eq!(f.display_doc_title, Some(false));
    assert!(f.pages[0].text.contains("Figure ??"));
    assert_eq!(f.info.producer.as_deref(), Some("pdfTeX-1.40.29"));
}

#[test]
fn missing_alt_is_kept_as_none() {
    let f = facts("noalt");
    assert_eq!(f.figures.len(), 2);
    assert_eq!(f.figures[0].alt.as_deref(), Some("example-image.pdf"));
}

#[test]
fn rejects_garbage() {
    assert!(extract_pdf_facts(b"not a pdf").is_err());
}
