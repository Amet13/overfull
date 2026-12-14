//! `locator.ts`: the source locator for PDF findings comes from proofback, which is a Node
//! package in the TypeScript build. The Rust binary has no Node, so the locator is absent: a
//! check that produced page-only problems keeps its report and adds the same single info note
//! as when proofback is not installed.

/// proofback, or `None` when it is not available (always, in the Rust binary until proofback's
/// own crate is linked in phase 5).
#[must_use]
pub fn load_proofback() -> Option<()> {
    None
}
