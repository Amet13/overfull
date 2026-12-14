//! `locator.ts`: the optional source locator for PDF findings.
//!
//! The TypeScript loads proofback's Node package, which is an optional dependency. The Rust
//! binary has no way to load a Node package, so no locator is ever available: a check that
//! produced a page-only problem keeps it as it was, with the one info note the TypeScript adds
//! when the package is missing (see `check.ts`).

/// One question for the locator: where in the sources is this page text?
pub trait Locator {
    /// The locations for each query, or `None` when the locator cannot answer.
    fn locate(&self, queries: &[serde_json::Value]) -> Vec<serde_json::Value>;
}

/// proofback's locator, or `None`: it is not available to the Rust binary.
#[must_use]
pub fn load_proofback() -> Option<Box<dyn Locator>> {
    None
}
