//! Mechanical fixes (`packages/core/src/fix`) and source locations for PDF findings
//! (`packages/core/src/locate.ts`). No I/O: the caller passes the file texts in.
//!
//! The fixers work on UTF-16 code units, like the TypeScript, so the offsets in an
//! [`Edit`] are the same numbers.
#![allow(clippy::too_many_lines, clippy::missing_panics_doc)]

mod fix;
mod locate;
mod scan;

pub use fix::{
    Edit, NO_FIX, Patch, Proposal, Skipped, apply_edits, fixable_rules, propose_fixes, unified_diff,
};
pub use locate::{LocateQuery, LocateResult, locate_problems, locate_query, page_only_problems};
pub use scan::{ALIGN, MATH, RAW, classify};

/// The JavaScript whitespace set (`\s`, `trim()`).
pub(crate) fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}
