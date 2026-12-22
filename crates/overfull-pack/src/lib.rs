//! `overfull pack` and `overfull check --supplement`, ported from
//! `packages/core/src/pack/index.ts` and `packages/core/src/supplement/index.ts`. Pure
//! functions only: the CLI reads the files and passes them in.
#![allow(clippy::too_many_lines, clippy::missing_panics_doc)]

mod extra;
mod js;
mod pack;
mod supplement;

pub use extra::{Flattened, SourceWarningInput, flatten, source_warnings};
pub use pack::{
    DEFAULT_MAX_FILE_BYTES, ExcludeReason, FlsInputs, PackCandidate, PackExclude, PackInclude,
    PackOptions, PackPlan, PackWarning, PackWarningInput, PackWarningRule, SourceFile,
    pack_warnings, parse_fls, plan_pack, size_warnings, strip_comments,
};
pub use supplement::{SupplementEntry, SupplementOptions, supplement_problems, supplement_rules};
