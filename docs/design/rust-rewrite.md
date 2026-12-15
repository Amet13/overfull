# Design: rewrite Overfull in Rust

Status: done. The Rust binary shipped as 0.3.0 with an unchanged contract; v0.4.0 runs the
website on the same crates as WebAssembly (phase 6), makes the Action a composite action around the
binary (phase 7) and removes the TypeScript packages and the tools that compared them with the Rust
code (phase 9). What follows is the history of how the port was checked: the scripts and
`packages/` it names are gone, `tests/golden/` stays. Their replacement for the v4 contract is
`scripts/test/contract-v4.test.ts`.

## Why

- One language with proofback, which is already Rust, so the two tools can share
  code instead of talking over a JSON boundary.
- One static binary: no Node, no `pnpm`, no `pdf.js`. Start-up goes from
  hundreds of milliseconds to a few.
- Faster checks on big projects, and a faster CI for this repository.
- The same core runs in the browser through WebAssembly, so the site's browser
  check and the CLI can never disagree.

## What does not change

The v4 interface is a promise, and the rewrite keeps it byte for byte:

- Commands, flags, exit codes (0, 1, 2, 70), config keys, `overfull.yml`.
- The JSON report (`schema_version`), SARIF, Markdown and annotation output.
- Rule ids and their `explain` text.
- The MCP tool names and their JSON.
- Interop v1 with proofback.

`scripts/test/contract-v4.test.ts` and the corpus are the contract. The
rewrite is not done in any phase until they pass against the Rust binary.

## Size of the job

| Part | TypeScript lines | Becomes |
| --- | --- | --- |
| `core/log` (build-log parser, rules) | 3,500 | crate `overfull-log` |
| `core/bib` | 800 | crate `overfull-bib` |
| `core/refs` (indexes, verdicts) | 6,300 | crate `overfull-refs` |
| `core/pdf` (facts, accessibility) | 1,400 | crate `overfull-pdf` |
| `core/venue` + `venues/*.yml` | 2,900 | crate `overfull-venue` |
| `core/report`, `core/fix` | 1,500 | crate `overfull-report` |
| `cli` (commands, guard, MCP) | 9,500 | crate `overfull-cli` |
| `action/` | small | a composite action that runs the binary |
| `site` browser check | Astro | the same page, loading the WASM build |

About 26,000 lines of source and 18,000 lines of tests. The tests are the
oracle, not throwaway work: each Vitest file becomes a Rust test or a shared
golden file.

## Crate layout

A Cargo workspace next to `packages/` (the TypeScript stays until the switch):

```text
crates/
  overfull-model     Problem, CheckResult, Report, RuleInfo; serde, no I/O
  overfull-log       log parser, build and output checks
  overfull-bib       BibTeX and biblatex parser and writer
  overfull-pdf       PDF facts and checks
  overfull-venue     venue profiles (built from venues/*.yml by build.rs)
  overfull-refs      reference verification (the only crate with a network)
  overfull-report    human, JSON, Markdown, SARIF, HTML, annotations; fixes
  overfull-wasm      wasm-bindgen entry for the browser (no network crate)
  overfull-cli       the `overfull` binary, guard, `mcp`
```

The `no I/O below the CLI` rule of `@overfull/core` stays: only `overfull-cli`
reads files, runs processes or opens sockets, and `overfull-refs` takes an
HTTP client as a trait, so WASM can pass the browser's `fetch`.

### Sharing code with proofback

- `proofback-synctex` replaces the `Locator` call that today goes through the
  optional `proofback` npm package. The CLI links it in; no subprocess.
- `proofback-pdf` and `proofback-tex` are the first candidates for the PDF
  facts and the LaTeX scanning. Phase 3 decides, after a spike, whether
  `overfull-pdf` is a thin layer on `proofback-pdf` or its own code.
- Shared pieces move to a small `latex-kit` workspace only if three crates need
  them. Until then Overfull depends on proofback's crates by git tag, so
  nothing is published before it has to be.
- The Interop v1 location type is defined once and used by both.

## The oracle

Nothing is rewritten by reading the old code and hoping. Each phase is checked
against the TypeScript build, which stays the reference until the switch.

1. **Golden reports.** Phase 0 runs the current `overfull check --json` on every
   `corpus/*` case, every template and every venue fixture, and commits the
   output under `tests/golden/`. A Rust phase passes when it reproduces them
   exactly (`insta` for the diffs).
2. **Differential run.** A script runs both binaries on the same input and
   compares JSON, SARIF, exit code and stderr. CI runs it on the corpus on
   every PR that touches `crates/`.
3. **Ported unit tests.** Each Vitest file is ported with its cases, so a Rust
   test names the same behaviour as the TypeScript one. Property tests move
   from `fast-check` to `proptest`.
4. **Contract test.** `contract-v4.test.ts` is turned into a language-neutral
   script that runs against whichever binary `OVERFULL_BIN` names.
5. **Fuzzing.** The log, bib and PDF parsers get `cargo fuzz` targets, as in
   proofback, because they read untrusted files.

## Phases

Each phase is its own PR or small series, merged on green checks. The
TypeScript build keeps shipping until phase 8.

| # | Phase | Done when |
| --- | --- | --- |
| 0 | Oracle and baseline | Golden reports, the differential script, the neutral contract test and a speed baseline are committed. No Rust yet. |
| 1 | Model, rules, log | `overfull-model`, the rule registry (`explain`) and `overfull-log` reproduce every build and output golden. |
| 2 | Bib and report | `overfull-bib` and every output format match, including HTML and `fix` preview. |
| 3 | PDF and venue | Facts and accessibility checks match on the corpus PDFs. Venue profiles generated from the YAML. |
| 4 | References | Verdicts match the recorded index answers in `bench/refs`, offline. Live indexes are checked in the monthly run only. |
| 5 | CLI | Every command, `guard` and `mcp` pass the neutral contract test. The Rust binary can run beside the Node one (`OVERFULL_ENGINE=rust` in the npm wrapper). |
| 6 | WASM and site | The browser check loads `overfull-wasm`; Playwright tests on the site pass. |
| 7 | Action | The Action downloads and checksums the binary and runs it; no bundled Node code. |
| 8 | Switch and release | **Needs Amet's approval.** The release pipeline builds the Rust binaries, the npm package becomes a thin wrapper like proofback's, Homebrew, Scoop, Docker and `install.sh` take the new binary. Shipped as 0.3.0 with an unchanged contract. |
| 9 | Removal | The TypeScript packages, Node tooling and `pdf.js` are deleted once the new release has run a month without a contract bug. |

Status of phase 0: done. Golden log reports (`scripts/golden.mjs`), CLI-level golden
reports (`scripts/cli-golden.mjs`, `tests/golden/cli/`, exit code, stdout and stderr in four
formats for every corpus case), the differential script (`scripts/differential.mjs`), the
neutral contract test (`scripts/contract.mjs`; `OVERFULL_BIN=… node scripts/…` for the last
three) and the speed baseline with its `hyperfine` script (`bench/speed/run.sh`) are in.

Status of phase 1: the crate `overfull-log` parses and analyses build logs and reproduces
the `build`, `output` and `parsed` sections of all 55 golden log files (`cargo test -p
overfull-log`). The rule registry (`log_rules`) equals `tests/golden/rules/log.json`, and
`scripts/log-fuzz.mjs` compares the TypeScript and Rust analysis on mutated corpus logs
(truncation, wrapping, non-ASCII, CRLF; 2,700 cases agree). The bibliography attribution
(`attribute_bibliography`, using `overfull-bib`) is ported with its unit tests, and
`scripts/bibliography-fuzz.mjs` compares it with the TypeScript on generated `.bbl`, `.bib` and
`.tex` sources (4,000 cases agree). Phase 1 is complete. The `rust-fuzz` job in `ci.yml` runs all four fuzz scripts (and `bib-fuzz --verify`) with fixed seeds on every pull request.

Status of the report half of phase 2: the crate `overfull-report` ports the human, JSON,
Markdown, SARIF and HTML formats, the GitHub annotations, and the sort, limit and dedupe
helpers. `scripts/report-fuzz.mjs` builds reports from the golden checks and from hostile
text (workflow commands, Markdown and HTML metacharacters, non-ASCII) and compares all eight
outputs with the TypeScript; 3,500 generated reports agree. Left: golden output files, and
`fix` preview wiring once the CLI crate exists.

Status of phase 3 (first slice): the crate `overfull-pdf` holds the PDF fact types, the
`pdffonts` parser, the unresolved reference and citation check (`pdf_output_problems`) and the
PDF rule registry with the veraPDF clause table (`tests/golden/rules/pdf.json`).
`scripts/pdf-fuzz.mjs` compares the TypeScript and Rust on generated page texts and `pdffonts`
tables (look-around patterns use `fancy-regex`). Second slice: the veraPDF
report parser (`parse_vera_pdf_report`, XML and JSON, merge by clause, pages from contexts)
reproduces `tests/golden/verapdf/*.json`; `scripts/verapdf-fuzz.mjs` compares 10,500 mutated
reports (entity and CDATA tricks, JSON value swaps) and runs in the `rust-fuzz` job. Third slice: the accessibility check (`accessibility_check`, root-cause grouping of veraPDF
clauses under `pdf-not-tagged`, source-scan problems taken as precomputed input until the
LaTeX layer is ported) reproduces `tests/golden/accessibility/cases.json`, and
`scripts/accessibility-fuzz.mjs` compares random facts and veraPDF results (4,000 cases agree)
in the `rust-fuzz` job. Fourth slice: the crate `overfull-venue` holds the profile types, the
built-in profiles, `resolve_profile`, `profiles_for_style_file`, `guess_venue` and
`document_class_name`. The venue data is generated from the YAML: `scripts/build-venues.mjs`
also writes `crates/overfull-venue/data/venues.json` (checked by `--check`), which the crate
embeds. `tests/golden/venue/*.json` and `scripts/venue-fuzz.mjs` (in the `rust-fuzz` job)
compare it with the TypeScript. Fifth slice: the LaTeX scanning layer (`overfull-venue::tex`:
`strip_comments`, `read_group`, `find_commands`, `grep_tex`, `cite_locations`, with the
UTF-16 look-ahead windows of the TypeScript) reproduces `tests/golden/tex/cases.json`, and
`scripts/tex-fuzz.mjs` compares it on generated sources (hostile braces, comments, non-ASCII,
astral characters, long windows; 30,000 cases agree) in the `rust-fuzz` job. Sixth slice: the
small venue checks `leftover-color`, `placeholder-text` (with the PDF page scan), the
`leftoversAllow` filter, `parse_aux_labels` and `infer_main_text_end` (`overfull-venue`), with
`tests/golden/venue-checks/cases.json` and `scripts/checks-fuzz.mjs` (23,000 cases agree) in the
`rust-fuzz` job. Seventh slice: the page limit (`page_limit_problems`, `page_limit_text`, floats
past the end label), the paper size and the text block check (`margin_problems`) in
`overfull-venue`, added to the same golden file and `scripts/checks-fuzz.mjs` (60,000 cases
agree, including fractional limits, odd `.aux` labels and missing PDFs). Eighth slice:
`draft_leftover_problems` and `disclosure_problems` (`VenueContext` now carries the TeX files),
in the same golden file and fuzz script (650 golden cases; 35,000 fuzz cases agree). Left: the
other venue checks (arXiv, layout, links), fact extraction (after the `pdf.js` versus `lopdf` spike) and `figureAltSourceProblems`. Ninth slice: `required_section_problems`, `checklist_problems` and `review_record_problems` (`VenueContext` now also carries the file list and the proofback round texts), in the same golden file and fuzz script (800 golden cases; 50,000 fuzz cases agree). Tenth slice: `stale_profile_problems` and `past_edition_limits` (`stale.ts`; `Date.UTC` quirks such as two-digit years and month overflow are kept; `now` is passed in milliseconds), in the same golden file and fuzz script; `Year::display` now prints exponent form like JavaScript. Eleventh slice: `anonymity_problems` plus `simple_macros`, `class_anonymity` and `author_names` (`anonymity.ts`; UTF-16 limits and JavaScript's non-unicode `/i` folding kept), in the same golden file and fuzz script (140,000 fuzz cases agree). Twelfth slice: `arxiv_problems` and the arXiv TeX Live table (`arxiv.ts`, `arxiv-texlive.ts`; `VenueContext` also carries `main`, `log` and `bbl`; `\\b` in the shell-escape pattern uses explicit ASCII lookarounds), in the same golden file and fuzz script (200,000 fuzz cases agree). Thirteenth slice: `layout_problems` (`layout.ts`; JavaScript's `\s`, `\b` and `\d` spelled out as ASCII classes and lookarounds, UTF-16 offsets for the preamble test), in the same golden file and fuzz script (300,000 fuzz cases agree). Fourteenth slice: `anonymity_link_problems` (`links.ts`; the `url` crate stands in for `new URL`, `unicode-normalization` for `normalize('NFD')`; `VenueContext` also carries `repo_owners`), in the same golden file and fuzz script (330,000 fuzz cases agree). Fifteenth slice: `figure_alt_source_problems` (the accessibility source scan; it lives in `overfull-venue` because it needs the tex layer, and `overfull-pdf` keeps taking its result as input; JavaScript's `\s` and `\b` spelled out), in the same golden file and fuzz script (18,000 fuzz cases agree). Left: fact extraction (after the pdf.js versus lopdf spike); then phase 4. Venue slice 16: the remaining anonymity checks and the venue orchestration in `overfull-venue`: `pdf_path_problems` and the home-directory pattern, `git_identity_problems`, `pdfauthor_source_problems`, `figure_filename_problems`, `image_metadata_problems` (PNG tEXt/iTXt, JPEG EXIF/XMP/COM, PDF info and XMP, read from the bytes in `VenueContext.images`), `style_file_problems` (SHA-256 via `overfull-refs`) and `venue_check`/`has_venue_rules` of `check.ts` (`anonymity_problems` now includes all of them). `tests/golden/venue-identity/cases.json` and `scripts/identity-fuzz.mjs` (30,000 cases agree) cover them; the script is not yet in the `rust-fuzz` CI job. Phase 3 now lacks only fact extraction.

Status of phase 4 (first slice): the crate `overfull-refs` holds the text normalization and similarity of `refs/normalize.ts` (`strip_markup`, `fold_text`, `normalize_title`, `title_similarity`, `fold_name`, `names_match` and the rest), checked by `tests/golden/refs/normalize.json` and `scripts/normalize-fuzz.mjs` (95,000 fuzz cases agree; the `rust-fuzz` job runs it). The fuzz found one TypeScript bug, fixed in the same change: `&constructor;` was decoded to the text of `Object.prototype.constructor`. Second slice: the identifier parsers (`parse_doi`, `parse_arxiv_id`, `parse_acl_id`, `parse_pmid`, `parse_pmcid` in `overfull-refs::ids`) and `kind.ts` (`identifiers_of`, `entry_kind`, `is_standard`, `not_indexed_reason`, `parse_openreview_id` in `overfull-refs::kind`; `url` crate for the OpenReview URL, `decodeURIComponent` and JavaScript's ASCII-only `/i` spelled out), checked by `tests/golden/refs/kind.json` and `scripts/kind-fuzz.mjs` (600,000 fuzz cases agree; the `rust-fuzz` job runs it). Third slice: the matcher (`match.ts`: `bib_facts`, `assess`, `distinctive_title`, `shares_an_author`, `as_mismatch`, `best_assessment` in `overfull-refs::matching`, and the `WorkRecord` types in `overfull-refs::types`), checked by `tests/golden/refs/match.json` and `scripts/match-fuzz.mjs` (300,000 fuzz cases agree; the `rust-fuzz` job runs it). Fourth slice: the record readers of the index clients (`from_csl` for CrossRef and doi.org, `from_open_alex`, `from_semantic_scholar` in `overfull-refs::sources`; `Number(...)` of CSL date parts, JavaScript truthiness and ASCII-only `/i` and `\b` kept), checked by `tests/golden/refs/sources.json` and `scripts/sources-fuzz.mjs` (150,000 fuzz cases agree; the `rust-fuzz` job runs it). The fuzz-adjacent review found one TypeScript bug, fixed in the same change: a Semantic Scholar publication type named like an `Object.prototype` key (`constructor`) was read as a type. Fifth slice: the readers of the other index clients (`parse_arxiv_feed`, `from_europe_pmc`, `from_dblp`, `sparql_words` and `parse_acl_bib` in `overfull-refs::clients`; UTF-16 date slices, `Number(...)`, JavaScript's `\s` and ASCII-only `\b` and `/i` kept), checked by `tests/golden/refs/clients.json` and `scripts/clients-fuzz.mjs` (80,000 fuzz cases agree; the `rust-fuzz` job runs it). The fuzz-adjacent review found one TypeScript bug, fixed in the same change: an entry type named like an `Object.prototype` key (`__proto__`) was read as an ACL record type. Sixth slice: dblp's SPARQL requests and rows (`sparql_url`, `word_search_query`, `word_hits`, `details_query`, `details_from_rows`, `sparql_rows` in `overfull-refs::sparql`; JavaScript's default `sort()` compares UTF-16 text, also of the years) and the CrossRef retraction reader (`retraction_of`, `notices_in`, `crossref_updates_url` in `overfull-refs::retraction`; a field of the wrong type is a `TypeError` that becomes "unexpected data", as in `readAnswer`), checked by `tests/golden/refs/sparql.json`, `tests/golden/refs/retraction.json` and `scripts/sparql-fuzz.mjs` (120,000 fuzz cases agree; the `rust-fuzz` job runs it). The TypeScript only gained exports of the pure parts. Seventh slice: the cache keys, lifetimes and freshness (`doi_cache_key`, `arxiv_cache_key`, `title_cache_key`, `cache_max_age`, `is_fresh` in `overfull-refs::cache`; the arXiv version is stripped like `/v\d+$/`, years print like `String(number)`) and the dependency-free `sha256_hex` of `sha256.ts`, checked by `tests/golden/refs/cache.json` and `scripts/cache-fuzz.mjs` (50,000 fuzz cases agree; the `rust-fuzz` job runs it; the async `cached()` wrapper stays with the HTTP layer). Eighth and ninth slices (hygiene helpers and verdict decisions) are in `overfull-refs::hygiene` and `overfull-refs::verdict`. Tenth slice: the Problem builders of `extra.ts` (`retracted_problems`, `retraction_unchecked_problems`, `published_version_problems`, `duplicate_problems`, `uncited_problems`, `truncated_authors_problems`, `unprotected_acronym_problems`, `inconsistent_venue_problems`, `missing_venue_doi_problems` and `venue_spelling` in `overfull-refs::problems`; JavaScript's `trim()`, UTF-16 lengths, `??` on empty strings and ASCII-only `/i` and `\b` kept), checked by `tests/golden/refs/problems.json` and `scripts/problems-fuzz.mjs` (90,000 fuzz cases agree; the CI job list gets it in a later change, because a `.github` edit needs a human merge). The fuzz-adjacent review found two TypeScript bugs, fixed in the same change: a `retraction.assertedBy` or an entry type named like an `Object.prototype` key (`constructor`) was read as a table hit. Eleventh slice: `entry.ts` (`generate_key`, `html_unescape`, `strip_pictographs`, `escape_loose_tex`, `escape_tex`, `sanitize_tex_value`, `entry_from_record`, `entry_from_publisher_bibtex`) and the provenance marker (`provenance_canonical`, `provenance_hash`, `mark_cited`, `provenance_of`, `is_author_provided`) with `has_valid_provenance` and `is_unproven` of `verify.ts` in `overfull-refs::entry`, checked by `tests/golden/refs/entry.json` and `scripts/entry-fuzz.mjs` (the fuzz covers emoji, entities, TeX escapes, publisher BibTeX and legacy ASCII-title hashes; 120,000 cases agree; the CI job list gets it in a later change, because a `.github` edit needs a human merge). A numeric entity naming a lone surrogate decodes to U+FFFD, since a Rust string cannot hold it. The fuzz-adjacent review found one TypeScript bug class, fixed in the same change: an entity name, a record type or a dblp venue named like an `Object.prototype` key (`constructor`) was read as a table hit. Twelfth slice: the `references` check (`check.ts`: `refs_check`, `cite_hint`, `bib_issue_problems`, `missing_keys` and the folding of many network failures into one problem, in `overfull-refs::check`; the rule table `refs_rules` is embedded from `crates/overfull-refs/data/rules.json`) and `reviewer.ts` (`open_item_places`, `reviewer_flagged_problems` in `overfull-refs::reviewer`; line numbers past `u32::MAX` are clamped), checked by `tests/golden/refs/check.json` and `scripts/check-refs-fuzz.mjs` (80,000 fuzz cases agree; the CI job list gets it in a later change, because a `.github` edit needs a human merge). `overfull-refs` now depends on `overfull-venue` for the cite scan. Left in phase 4: the HTTP-driven orchestration of `verify.ts`, then the HTTP layer (`findRetractions`, the index lookups) against `bench/refs` recordings.

Phases 1 to 4 can run in parallel after phase 0, because the crates only meet
in the CLI.

Status of phase 5 (first slice): the crate `overfull-cli` (binary `overfull`) holds the dispatch of `main.ts` (help, `--version`, unknown command with the closest-match hint, exit codes 0/1/2/70, the `--json` error shape, the GitHub Actions guard with `stop-commands`), `io.ts` (color rules, `json_out` with `tool`, `version` and `schema_version` first), a token-by-token port of Node's strict `util.parseArgs` that reproduces the usage error messages of `args.ts` (`scripts/args-fuzz.mjs`: 100,000 random argument lists agree with Node), the output-safety half of `safety.ts` and `@overfull/core/text` (`one_line`, `safe_lines`, the neutralizing writer), `closest()` of `config.ts`, and `explain` in full (list, JSON, colors, dynamic `verapdf-...` ids, unknown-rule hints). Version, the help text of every command and the rule table come from `crates/overfull-cli/data/cli.json`, written from the TypeScript build by `scripts/build-cli-data.mjs` (`--check` finds it stale); `tests/registry.rs` checks that the Rust `log_rules()` and `pdf_rules()` equal their rows, and the venue, refs, supplement and PDF-image rules stay in the table until their registries are ported. `scripts/cli-differential.mjs` runs 498 invocations (every rule, `--help` of every command, errors, `NO_COLOR`/`FORCE_COLOR`, `GITHUB_ACTIONS`) against both binaries and they agree; `OVERFULL_SKIP_MCP=1 OVERFULL_BIN=target/release/overfull node scripts/contract.mjs` passes (the MCP items wait for `mcp`). Every other command answers `--help` and otherwise exits 70 with a note, so its usage errors (unknown flags) are not reproduced yet. Left: `doctor`, `check`, `build`, `fix`, `cite`, `pages`, `diff`, `pack`, `init`/`adopt`, `guard` and `mcp`, plus the path validators of `safety.ts`.

Status of phase 2: the crate `overfull-bib` ports the BibTeX and biblatex parser, name
splitting, TeX-to-text, cited keys from `.aux` and `.bcf` files and entry formatting. It
reproduces `tests/golden/bib/` (all 30 `.bib` files of the repository, as JSON) in `cargo test
-p overfull-bib`, and `scripts/bib-fuzz.mjs` compares it with the TypeScript on mutated copies
(1,500 cases agree). Left: the report formats (`overfull-report`) and the bibliography
attribution of build-log problems (`bibliography.ts`, now ported in `overfull-log`).

## Speed

Targets, measured and published in `bench/speed/` (`hyperfine` on a Linux
runner, the machine named in the file, median of 20 runs):

| Measure | Today (to be recorded in phase 0) | Target |
| --- | --- | --- |
| `overfull --version` | Node start-up | under 10 ms |
| `check` on a clean one-page paper | | under 50 ms |
| `check` on a 200-page thesis with 500 references, cache warm | | under 300 ms |
| Binary size, stripped | Node plus `node_modules` | under 15 MB |

The Rust CI is built to be fast on the free tier:

- Linux jobs only for tests, lint and the differential run. No new macOS or
  Windows jobs on pull requests; those targets are built on release only, and
  cross-checked with `cargo check --target` from Linux.
- `Swatinem/rust-cache`, `cargo nextest`, `mold` as the linker, `sccache` for
  the WASM build, `RUSTFLAGS` the same everywhere so caches hit.
- `cargo fmt`, `clippy` and `cargo deny` run in parallel with tests, not before.
- A `changes` job (it exists today) skips the Rust or the Node jobs when only
  the other side changed. Today a green run takes about 4 to 5 minutes; the
  goal for a Rust-only change is under 3 minutes.
- After phase 9 the Node jobs, `pnpm install` and the 18,000 test lines of
  Vitest are gone.

## Risks and how they are handled

- **PDF parsing (spike done, see "PDF fact extraction").** `pdf.js` is mature; the Rust
  path is `pdf_oxide` (pure Rust, MIT or Apache-2.0), which agrees with `pdf.js` on every
  fact that drives a rule on the 16 PDFs of the repository. Open: run the differential on
  the `tests/papers` PDFs (needs `pdflatex`, absent in the session that did the spike), on
  scanned and encrypted files, and on files with Type 3 fonts or rotated text. If a gap
  shows up there, the fallback below applies.
- **Reference checks are network code.** Verdict logic is pure and tested
  against recorded answers; only the HTTP client differs between the CLI
  (`ureq` with rustls) and the browser (`fetch`).
- **Drift.** While two implementations exist, a new rule or fix is added to
  both, or it waits. The differential run in CI fails when they disagree.
  This is the main reason to keep the rewrite quick once phase 1 starts.
- **Regex dialects.** The TypeScript uses JavaScript regular expressions. Rust's
  `regex` has no look-around; the few patterns that need it are rewritten by
  hand and covered by the goldens, with `fancy-regex` as a last resort.
- **Months of churn.** Each phase is shippable on its own and the old tool keeps
  working, so stopping after any phase loses nothing.

## What Amet decides

1. Phase 8: whether the switch ships as 4.x or 5.0. The recommendation is 4.x,
   because the contract is unchanged and users should not need to act.
2. Phase 8: the release pipeline change, when its PR is ready.

Everything before that is done under the standing rule of auto-merge on green
checks.

## Rules added while the port is under way

New rules land in TypeScript first, with a Vitest file that is the oracle, and are
ported mechanically with their tests. Rules to port after the venue crate exists:

- `placeholder-text` (`packages/core/src/venue/placeholder-text.ts`, test
  `packages/core/test/placeholder-text.test.ts`): Lorem ipsum, `\lipsum`, `todonotes`
  and `TODO`/`FIXME`/`XXX` markers, plus a PDF page scan (`facts.pages`) for text the
  sources do not explain.
- `low-resolution-image` (`parsePdfimages`, `lowResolutionImageProblems`, `measuredPdfProblems` in
  `packages/core/src/pdf/images.ts`, test `packages/core/test/pdf-images.test.ts`, golden
  `tests/golden/pdf/images.json`): port into `overfull-pdf` with the `pdfimages -list` parser.
- `figure-text-too-small` (`smallTextProblems` in `packages/core/src/pdf/small-text.ts`, `smallTextOf` in `extract.ts`, test
  `packages/core/test/pdf-small-text.test.ts`): port into `overfull-pdf` with the text-size extraction.
- `anonymity-pdf-path` (`pdfPathProblems` in `packages/core/src/venue/anonymity.ts`, test
  `packages/core/test/anonymity-pdf-path.test.ts`): home-directory user names in PDF metadata and text.
- `anonymity-git-identity` (`gitIdentityProblems` in `packages/core/src/venue/git-identity.ts`, test
  `packages/core/test/anonymity-git-identity.test.ts`): git `user.name` and remote owner in PDF metadata and text; the CLI
  passes `VenueContext.gitUserNames` (`gitUserNames` in `packages/cli/src/git-remote.ts`).
- `anonymity-image-metadata` (`imageMetadataProblems` in `packages/core/src/venue/image-metadata.ts`, test
  `packages/core/test/anonymity-image-metadata.test.ts`): PNG, JPEG and PDF figure metadata; the CLI passes
  `VenueContext.images` (bytes from `readImages`).
- `anonymity-pdfauthor-source`, `anonymity-figure-filename` (`packages/core/src/venue/source-metadata.ts`, test
  `packages/core/test/anonymity-source-metadata.test.ts`, corpus `tests/papers/neurips-indirect-meta`): source-side
  `pdfauthor` and figure file names; pure functions of `texFiles`, ported with `anonymity.ts`.
- `leftover-color` (`packages/core/src/venue/leftover-color.ts`, test
  `packages/core/test/leftover-color.test.ts`): primary-color text, `soul` and `changes` markup.
- `draft-leftovers` (`packages/core/src/venue/draft-leftovers.ts`, test
  `packages/core/test/draft-leftovers.test.ts`): draft watermarks, and `lineno` for arXiv.
- `pack` (`packages/core/src/pack/index.ts`: `parseFls`, `planPack`, `stripComments`, `packWarnings`; test
  `packages/core/test/pack.test.ts`, golden `tests/golden/pack/pack.json`): port as a module of the
  CLI crate with the same golden file. `packWarnings` also takes `names` and `sources` for `comment-author-name`
  (author names in archived comments); its case is in the `warnings` list of the golden file.

Hygiene helpers ported (`truncates_authors`, `unprotected_acronyms` in `overfull-refs::hygiene`), checked by `tests/golden/refs/hygiene.json` and `scripts/hygiene-fuzz.mjs` (240,000 fuzz cases agree; the fuzz found that a backslash before an astral character skips one UTF-16 unit and no letters). The `rust-fuzz` job runs it; the Problem builders in `extra.ts` follow with the verdict logic. TypeScript-only (golden fixture in place, `venueSpellings` in `hygiene.json`): `venueSpelling` and `inconsistentVenueProblems` (#195).

Verdict decisions ported (`overfull-refs::verdict`: `from_assessment`, `with_broken_ids`, `no_match`, `not_found_quorum`, `to_matched`, `is_skipped`, `sources_text`, `last_failures`, `failures_text`, and the `RefResult`/`Evidence` types), checked by `tests/golden/refs/verdict.json` and `scripts/verdict-fuzz.mjs` (120,000 fuzz cases agree; the `rust-fuzz` job runs it, and now `hygiene-fuzz.mjs` too). The TypeScript only gained exports. One deliberate difference: `from_assessment` compares the assessed record with the retitled arXiv record by value, where the TypeScript compares object identity.

Status of the fix preview and locate (phase 2): the crate `overfull-fix` ports `fix/scan.ts` (`classify`), `fix/index.ts` (`propose_fixes`, `apply_edits`, `unified_diff`, `fixable_rules`; the fixers work on UTF-16 units so the edit offsets are the same numbers) and `locate.ts` (`locate_query`, `page_only_problems`, `locate_problems` with the locator passed as a closure), checked by `tests/golden/fix/cases.json`, the corpus `fixed.tex` files and `scripts/fix-fuzz.mjs` (100,000 fuzz cases agree; the CI job list gets it in a later change, because a `.github` edit needs a human merge). The TypeScript scanner lost a constructor parameter property so that Node can run it without a build step. Left: `overfull fix` wiring in the CLI crate.

Status of pack and supplement (phase 5, the CLI-side pure logic): the crate `overfull-pack` ports `pack/index.ts` (`parse_fls`, `plan_pack`, `strip_comments`, `pack_warnings` with the `comment-author-name` scan) and `supplement/index.ts` (`supplement_problems`, `supplement_rules`; the home-path pattern's `\b` is an ASCII look-ahead, the e-mail finder works on bytes, `toFixed` ties round away from zero and strings sort by UTF-16 units like JavaScript), checked by `tests/golden/pack/pack.json` (the fixtures `pack.test.ts` reads), `tests/golden/pack/cases.json` (700 captured cases) and `scripts/pack-fuzz.mjs` (100,000+ fuzz cases agree; the CI job list gets it in a later change, because a `.github` edit needs a human merge). Left: the CLI wiring (reading the folder or the zip, writing the archive).
Measured PDF checks ported (`overfull-pdf`: `parse_pdfimages`, `low_resolution_image_problems`, `small_text_problems`, `type3_font_problems`, `measured_pdf_problems`, `ImageOptions`, and the rules `image_rules`, `small_text_rules`, `type3_rules`; `PdfFacts.images` and `PdfPage.small_text` are new fact fields), checked by `tests/golden/pdf/images.json`, `tests/golden/pdf/measured.json` and `scripts/measured-fuzz.mjs` (24,000 fuzz cases agree; JavaScript `Number(...)` of the table columns, `String(number)` exponent forms and `Math.round` kept). One deliberate difference: a `pdfimages` page that is not a whole non-negative number is clamped in the problem location, because `Location::page` is a `u32`. Left in `pdf`: `extract.ts` (after the pdf.js versus lopdf spike). The CI job list gets `measured-fuzz.mjs` in a later change, because a `.github` edit needs a human merge.

Phase 4, network side (`overfull-refs`): the polite HTTP client of `http.ts` (`HttpClient` over the `HttpGet` trait and the `Clock` trait: first-byte and total timeouts, one retry on 429/5xx honoring `Retry-After`, per-host spacing, the circuit breaker, `get_json`, `list_in`, `retry_after_ms`), the index fetchers of `sources/*` (`fetch.rs`), `search.rs` (cached lookups, `title_search` in waves), `lookup.rs` (`query_kind`, `pick_title_match`, `lookup`), `find_retractions`/`attach_retractions` (`retraction.rs`) and the orchestration `verify_entries` of `verify.ts`. The network is a trait: `replay::ReplayHttp` answers from the recordings of `tests/fixtures/core/refs` (offline tests), and `ureq_client::UreqHttp` (feature `ureq`, rustls, blocking, no async runtime) is the real one. Time and sleeping are the injectable `Clock` (`ManualClock` in tests). `tests/golden/refs/verify.json` and `scripts/verify-fuzz.mjs` replay the recordings through the TypeScript `verifyEntries` and `lookup` (one entry at a time, as `bench/refs/run.mjs`) and through Rust and compare the RefResult lists, the requests made and the cache keys written; scripted answers cover the HTTP client, random input the pure helpers. Deliberate differences: entries are verified one at a time (the concurrent lanes, the per-host in-flight limits and the single probe request of an unproven host only matter with concurrency); the sources of one search wave are asked in order and their answers visited afterwards; `Date.parse` reads the HTTP date formats and ISO 8601 only; the dblp tie-break `localeCompare` is ICU's root order for ASCII; a date without a zone is read as UTC. The TypeScript only gained an export (`retryAfterMs`). The CI job list gets `verify-fuzz.mjs` in a later change, because a `.github` edit needs a human merge.

Status of `init` and `adopt` (phase 5): `overfull init [thesis|paper] [dir]`, `init --here` and `adopt` are ported (`adopt.rs`: detection of main file, engine, bibliography, backend and venue profile, the `overfull.yml`, `.latexmkrc`, Makefile and workflow renderers, the plan and its application with symlink guards and hook-settings merge; `templates.rs` and `build.rs`: the `templates/` folder is compiled into the binary, with the agent kit and the typo hint for template names; `commands/init.rs`: argument handling, `git init`, the `references.mailto` offer, `--json`). `scripts/cli-differential-fixtures.mjs` runs about 13,000 invocations in temporary folders (the `init-template`, `adopt-detect` and `adopt-files` scenarios) against both binaries and compares stdout, stderr, exit codes and the created files byte for byte (hashes of every file, link targets, a `pre-commit` hook); all agree. The question about `references.mailto` and the three yes/no questions need a terminal and are not part of the comparison.

Status of `cite` (phase 5): `commands/cite.rs` in `overfull-cli` ports `commands/cite.ts` on top of `overfull-refs::lookup` and the blocking `ureq` transport (the `ureq` feature of `overfull-refs`): the query and flag checks, `--key`/`--year` validation (JavaScript `Number()` for the year), the project and bibliography location, the existing-entry check (DOI, eprint, key with a similar title), unique keys, the file's line endings, the `x-overfull` provenance marker, the ambiguous and not-found outputs and the `--json` shapes. The lookup is injected, so the Rust tests (`commands::cite::tests`) run offline with fakes. Left in phase 5: `check`, `build`, `pack`, `init`/`adopt`, `mcp`, and the project layers `pages` and `diff` wait for.

Status of phase 5 (report renderer): `overfull-cli::report` ports `report.ts` (`render_report` for json, markdown, annotations, sarif, html and gcc, with the SARIF fallback file read through `load_config`, and the rule table of `explain` as the SARIF rule registry) and `exitCodeFor` of `check.ts` (`exit_code_for`), checked by `crates/overfull-cli/tests/report.rs`. Left for `check` and `build`: the `runCheck` orchestration, which waits for the PDF fact extraction.

Status of `pack` (phase 5): `overfull pack` is ported (`commands/pack.rs`: the plan from the `.fls` file with `overfull-pack`, the staging copy with `--strip-comments`, `tar -czf`, `--list`, `--json`, and `--verify`, the clean two-pass `pdflatex` rebuild of `pack-verify.ts`), with `git_remote.rs` (`git-remote.ts`) and `supplement.rs` (`supplement.ts`: folder walk and zip central-directory reader, inflate through `flate2`). The `pack` scenario of `scripts/cli-differential-fixtures.mjs` (about 290 runs; fake `pdflatex` scripts for the verify paths) compares stdout, stderr, exit code, the project folder and the unpacked archive; all agree. Left: the `check --profile arxiv` step of `--verify` waits for the `check` command (an `ArchiveChecker` trait takes it; without one the verify report says the check could not run), and the supplement reader has unit tests only.

Status of `build` (phase 5, `overfull-cli::commands::build`): `build.ts` is ported, with latexmk arguments, engine resolution (local, Docker, the `.bat` refusal), the up-to-date check from the `.fls` file, progress lines, install-on-demand with `tlmgr` (local, or one Docker container; self-update, retries, frozen repositories after a TeX Live rollover), bibliography attribution, the report and `--json`. Not ported: reading PDF facts (pdf.js, pdffonts, pdfimages) into the output check; the Rust `build` reports the log's output check alone, as the TypeScript does for an unreadable PDF. `scripts/cli-differential.mjs` now also runs offline scenarios for `cite` and `build` (`scripts/cli-differential-cite-build.mjs`): `cite` answers from the recorded indexes through `OVERFULL_TEST_RECORDINGS` (honoured only with `NODE_ENV=test`, like `OVERFULL_TEST_NO_SPACING`; `scripts/cli-differential-replay.mjs` gives the Node.js CLI the same hook, `overfull-cli::test_hooks` the Rust one), and `build` runs against stub `latexmk`, `docker` and `tlmgr` scripts on `PATH` that write the logs of `corpus/`.

## PDF fact extraction (phase 3 spike)

`overfull_pdf::extract_pdf_facts(&[u8]) -> Result<PdfFacts, ExtractError>` is the port of
`extractPdfFacts` (`packages/core/src/pdf/extract.ts`). `scripts/pdf-extract-diff.mjs` is the
oracle: it runs the TypeScript (pdf.js) and the `extract` example of `overfull-pdf` on every
PDF in the repository, on the `tests/papers` PDFs when `pdflatex` is installed, and on 11
synthetic PDFs it writes (small and scaled text, two columns, rotation, crop box, UTF-16
info strings, XMP, viewer preferences, a struct tree with a role map, Alt text and figures on
two pages, an empty struct tree). Result: 16 PDFs, 12 identical, 4 with tolerated differences
only, 0 failing. Not in CI yet: `pdf_oxide` builds a cdylib and a staticlib as well, so a cold release build took more than the 15 minute limit of the `rust-fuzz` job and cancelled it. The extraction is therefore the opt-in cargo feature `extract` of `overfull-pdf` (`cargo test -p overfull-pdf --features extract`; the script builds it itself). A follow-up that edits `.github/` should add a job that runs the script on a cached build, then make the feature default.

**Crates evaluated** (pure Rust and licence compatible unless noted):

| Crate | Licence | Verdict |
| --- | --- | --- |
| `pdf_oxide` 0.3 | MIT or Apache-2.0 | Chosen. Spans with font size, baseline and width; struct tree; XMP; mark info; object access (`load_object`, `catalog`, `trailer`). 172 crates in the tree, builds without system libraries. Its text is in its own reading order; `TextSpan::sequence` restores content-stream order. |
| `lopdf` 0.48 | MIT | Object model only. Text needs our own font encoding, ToUnicode and glyph advance code, which is most of the work. Fine as a second reader later. |
| `hayro-syntax`/`hayro-interpret` 0.10 | Apache-2.0 or MIT | Glyph-level interpreter (good basis if `pdf_oxide` ever falls short), no text assembly, no struct tree API. 65 crates. |
| `pdfium-render` | MIT or Apache-2.0 | Needs the pdfium binary: a system library on CI. Rejected. |
| `mupdf` | AGPL-3.0 | Licence incompatible. Rejected. |
| `pdf-extract` | MIT | Built on `lopdf`, no positions. Rejected. |

**What agrees** (exact): page count, page size in mm (crop box, media box, inheritance,
`/Rotate`), tagged flag, `hasStructTree`, language (`/Lang`, then XMP), title (Info, then XMP),
`displayDocTitle` (including the absent-dictionary case), PDF/UA part, Info and XMP fields,
`figures` with their Alt text and page (UTF-16 and PDFDocEncoding strings, one `RoleMap`
step), `smallText` (sizes and words), page size and text of rotated pages, text box (mm,
tenths) and the four text edges (text), on all 16 files.

**Accepted deviations** (reported as tolerated by the script):

1. Page text white space: `pdf.js` joins items with `hasEOL` and no space at some item
   borders ("Section 1.Image"); Rust inserts a space or a line break by position, and
   keeps a leading or trailing space that is in the file. The words and their order agree,
   so the rules that scan text (`??`, placeholders, anonymity, page-limit) agree.
2. Edge rectangles differ by up to 3 pt at a line end (glyph advance of the last
   character) and by float precision (`f32` spans). The text box in mm agrees.
3. Text beyond the page edge: `pdf.js` drops glyphs that start outside the page; Rust keeps
   them, so an overfull line is measured to its true end (`textBox.rightMm` is then larger
   than the page width, and `margin` findings are more accurate than the TypeScript).
4. Struct tree: figures are listed per page in structure order (pdf.js uses MCID order); a
   figure with no marked content is not listed on any page; `/OBJR` kids do not count as
   content; XMP `dc:title` takes the `x-default` entry (pdf.js concatenates all language
   entries, which `dedupeRepeat` only repairs when they are equal).

**Known gaps** (not exercised by the 16 files; the first run on a larger corpus should check them):

- Text order on pages where the content stream is not in reading order, and `hasEOL`-style
  line breaks on rotated or vertical text: only unrotated pages get a text box, as in the
  TypeScript, but `smallText` on rotated text depends on `pdf_oxide`'s `font_size` being
  the effective size (checked for `cm` scaling, not for `Tm` scaling with `Tf 1`).
- Encrypted files (pdf.js tries the empty password; `pdf_oxide` opens RC4 and AES with it
  too, untested here), damaged xref tables (both recover, differently) and files whose
  page tree has loops (guarded by a depth limit).
- `images` (`pdfimages -list`) and `fonts` (`pdffonts`) were never part of
  `extractPdfFacts`: the CLI adds them from the poppler tools, and `parse_pdffonts` and
  `parse_pdfimages` port those parsers. The Rust CLI keeps shelling out to them.
- Speed and size: `pdf_oxide` adds 172 crates (about 2 minutes of cold dev build) and a
  cdylib and staticlib of several GB in `target/`. A cold release build of the example
  takes 4 to 6 minutes on a multi-core machine, hence the opt-in feature.

**Fallback if the larger corpus shows a gap.** Keep `pdf_oxide` for metadata, page boxes,
tagged flag and struct tree (all exact), and take page text and small text from
`pdftotext -bbox-layout` and `pdffonts`, which the TypeScript already shells out to when
poppler is installed. That changes the contract in one way: `facts` would depend on poppler
being present for text rules, so those rules would need the same "tool missing" note that
`figure-text-too-small` and `low-resolution-image` already give when `pdfimages` is absent.

**Status (phase 5, `check`).** `overfull check` is ported: `check.rs` (the orchestrator of
`check.ts`), `report.rs`, `commands/check.rs` (flags, `--write`, `--watch` with Ctrl-C through
`ctrlc`), `supplement.rs` (folder and zip readers), `pdf_read.rs` (pdf_oxide facts plus
`pdffonts`/`pdfimages`, in Docker when poppler is missing) and `adopt.rs` (the venue guess
without overfull.yml). `fix` now runs this pipeline (`CheckBackend`). Oracle: `cli-golden.mjs`
(55 cases x 4 formats) and the `check-flags`, `check-pdf` and `fix-check` scenarios of
`cli-differential.mjs` agree with the Node.js build. Known gaps: the YAML syntax error text of
`overfull.yml` differs from the `yaml` package's; the locator (proofback) is a Node package, so
page-only findings keep their page and get the `pdf-source-unlocated` note; pdf_oxide joins some
text runs with a space where pdf.js does not (`thesis.pdf` evidence text).

Status of `init` and `adopt` (phase 5): `overfull init [thesis|paper] [dir]`, `init --here` and `adopt` are ported (`adopt.rs`: detection of main file, engine, bibliography, backend and venue profile, the `overfull.yml`, `.latexmkrc`, Makefile and workflow renderers, the plan and its application with symlink guards and hook-settings merge; `templates.rs` and `build.rs`: the `templates/` folder is compiled into the binary, with the agent kit and the typo hint for template names; `commands/init.rs`: argument handling, `git init`, the `references.mailto` offer, `--json`). `scripts/cli-differential-fixtures.mjs` runs about 13,000 invocations in temporary folders (the `init-template`, `adopt-detect` and `adopt-files` scenarios) against both binaries and compares stdout, stderr, exit codes and the created files byte for byte (hashes of every file, link targets, a `pre-commit` hook); all agree. The question about `references.mailto` and the three yes/no questions need a terminal and are not part of the comparison.

Status of `cite` (phase 5): `commands/cite.rs` in `overfull-cli` ports `commands/cite.ts` on top of `overfull-refs::lookup` and the blocking `ureq` transport (the `ureq` feature of `overfull-refs`): the query and flag checks, `--key`/`--year` validation (JavaScript `Number()` for the year), the project and bibliography location, the existing-entry check (DOI, eprint, key with a similar title), unique keys, the file's line endings, the `x-overfull` provenance marker, the ambiguous and not-found outputs and the `--json` shapes. The lookup is injected, so the Rust tests (`commands::cite::tests`) run offline with fakes. Left in phase 5: `check`, `build`, `pack`, `init`/`adopt`, `mcp`, and the project layers `pages` and `diff` wait for.

Status of phase 5 (report renderer): `overfull-cli::report` ports `report.ts` (`render_report` for json, markdown, annotations, sarif, html and gcc, with the SARIF fallback file read through `load_config`, and the rule table of `explain` as the SARIF rule registry) and `exitCodeFor` of `check.ts` (`exit_code_for`), checked by `crates/overfull-cli/tests/report.rs`. Left for `check` and `build`: the `runCheck` orchestration, which waits for the PDF fact extraction.
Status of `mcp` (phase 5): `overfull mcp` is ported (`commands/mcp.rs`; `mcp/protocol.rs` the dual-era JSON-RPC core, `mcp/stdio.rs` the newline framing with the 4 MB limit, `mcp/paging.rs` cursors, paging and the report output schema, `mcp/tools.rs` the eight tool definitions with their argument schemas, the argument validator and the handlers, which run the CLI in-process through `main_with` with an in-memory `Io`). The tools that call `check`, `cite`, `build`, `fix` or `pages` work as soon as those commands answer in the Rust binary; until then they report the command as not available. The `mcp` scenario of `scripts/cli-differential-fixtures.mjs` (about 290 runs: both eras, malformed messages, every argument validation, `explain`, `pack`) agrees with the Node.js server (replies are compared as a set: the Node.js server answers requests that wait for a tool after the others); `scripts/contract.mjs` without `OVERFULL_SKIP_MCP` passes against the Rust binary.

Status of phase 8 (switch): approved by Amet with an unchanged contract; released as 0.3.0. It lands in three pull requests so that what the guard allows merges unattended. (1) `npm/` (a thin launcher in the style of proofback's `npm/`, with `OVERFULL_RUST_BIN` and `OVERFULL_ENGINE=node` + `OVERFULL_NODE_CLI` to run the TypeScript build side by side), `packaging/pack-npm.mjs` (builds `overfull-node.tgz`, a release asset; Overfull is still not on npm), `scripts/test-npm-wrapper.sh` (the launcher's tests and the neutral contract test through it), `bump-version.mjs` now also moves `npm/package.json` and the version in `crates/overfull-cli/data/cli.json`, and the docs. (2) The protected files: `install.sh`, `install.ps1` (native executable only), `docker/Dockerfile` (a `builder` stage compiles the crate; the images lose Node.js) and `update-pins.mjs` (Rust version instead of Node.js). (3) The workflows (`release.yml` builds the Rust binaries and the launcher tarball, `image.yml`, `ci.yml` fuzz and `extract` jobs), which needs a person's merge. Release asset names stay (`overfull-linux-x64`, `overfull-win-x64.exe`, and the `.gz` copies), so Homebrew, Scoop, Nix and `packaging/generate.mjs` did not change; `overfull.cjs` is no longer released. Phase 9 removes the TypeScript packages once the first Rust release has run for a month.

Status of phase 6 (first slice): the crate `overfull-wasm` is the browser entry. `check_log` (the build and output checks of a log, as the JSON report) and `render` (a JSON report as json, markdown, html or human) are plain Rust functions that `wasm-bindgen` exports as `checkLog` and `render`; `crates/overfull-wasm/tests/api.rs` compares the build and output sections of all 55 corpus logs with `tests/golden/log`, and `scripts/wasm-smoke.mjs <dir>` runs the same comparison against the real `wasm32-unknown-unknown` build through `wasm-bindgen --target nodejs` (release module about 3 MB before `wasm-opt`). The crate does not inherit the workspace's `unsafe_code = "forbid"` because the `wasm-bindgen` macros expand to unsafe code; it has none of its own. Second slice: `checkReferences` (`check_references`: parse the `.bib` files, match the keys the `.aux` files cite, run the offline references check; the offline branch of `site/src/scripts/pipeline.ts`) is in the entry, checked by `tests/golden/wasm/references.json` (made by `scripts/wasm-references-golden.mjs`, 24 cases from the corpus `.bib` files, with `--check`) in `cargo test -p overfull-wasm` and in the real-WebAssembly `scripts/wasm-smoke.mjs`. Third slice: `checkVenue` (profile id, PDF facts, `.aux`, TeX sources, log, file list, review rounds; `check_venue`) and `checkAccessibility` (facts at the profile's level, veraPDF unavailable as in the browser; `check_accessibility`) are in the entry, checked by `tests/golden/wasm/venue.json` (378 cases: every corpus `main.tex` under six profiles, and PDF facts of several sizes and page counts) and `accessibility.json` (240 cases), both made by the TypeScript (`scripts/wasm-venue-golden.mjs`, `scripts/wasm-accessibility-golden.mjs`, each with `--check`) and run in `cargo test -p overfull-wasm` and in the real-WebAssembly `scripts/wasm-smoke.mjs`. Fourth slice: `pdfFacts(bytes)` (`pdf_facts`, the `extract` feature of `overfull-pdf`, which builds for `wasm32-unknown-unknown`) reads a PDF in the browser and returns the facts `checkVenue` and `checkAccessibility` take; `cargo test -p overfull-wasm` and `scripts/wasm-smoke.mjs` run the three PDF fixtures through it. Fifth slice (phase 6 done): `checkAll` is the whole browser check (the old `site/src/scripts/pipeline.ts`: profile detection, build and output from the logs, the PDF's output and accessibility checks, references, venue, the merge of duplicate findings); `referencesToCheck` and `verifyReferences` run the online lookups in chunks that the page drives (progress, Stop), through a blocking request that the page's worker supplies (`overfullSyncGet`, a synchronous `XMLHttpRequest`); `rules`, `rule`, `veraPdfClauses` and `profiles` give the site its build-time data; `render` also prints `terminal`. The site builds the module with `scripts/build-wasm.sh` (installed by `scripts/install-wasm-tools.sh`), runs it in a worker, and no longer depends on `@overfull/core` or pdf.js. CI builds it in the node and site jobs.
