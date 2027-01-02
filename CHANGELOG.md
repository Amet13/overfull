# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/) and this project follows [Semantic Versioning](https://semver.org/) for template releases.

## [Unreleased]

### Added

- New venue rule `hidden-text`: text a reader cannot see (white, invisible render mode, near-zero size) that is addressed to a reviewer or a model, which venues desk-reject as prompt injection. An error under the ICML, CVPR, ACL and EMNLP profiles, a warning otherwise (#490).
- `overfull check` accepts the paper's folder (`overfull check .`): it checks the project there, as if run in that folder (#492).

### Changed

- Venue rule update: new profile `ijcai-2027` (IJCAI-ECAI main track, deadline 2027-01-11).
- Venue rule update: new profile `colm-2026` (COLM, 9 pages of main text), from the 2026 call and template; COLM 2027 has no call yet (#504).
- Venue rule update: new profile `uai-2027` (UAI, 8 pages of main text, AI Use Statement required, deadline 2027-02-26).

### Fixed

- Venue checks skip a `.sty` file that nothing loads (a style of another venue left in the folder no longer gets `layout-tampering` warnings).
- `icml-2027` no longer warns that the style file is modified for the `icml2027.sty` ICML
  now ships (dated 2026/12/02).
- `pack --main` and `diff --main` look for the build files of that file; before, `pack --main paper.tex` asked for `main.fls`.
- A `main.tex` that another document `\input`s is no longer taken for the main file; before, `check` asked for a build that had already been made.
- `overfull check` no longer hangs on a long paper (the venue check ran forever on a 170 KB `.tex`), and finds leftovers and checklist answers near the end of a very long one instead of missing them.
- A BibTeX paper that cites a key in another case than the `.bib` file (`\citep{MathVista}` for `mathvista`) no longer gets `citation-key-missing`; BibTeX finds it. With biblatex the case still counts.

## [v0.6.1] - 2026-12-28

### Changed

- Venue rule update: new profile `acl-2027` (ARR January 2027 cycle, deadline 2027-01-04), and `icml-2027` now notes the submission fee whose non-payment by 2027-01-28 desk-rejects a paper.

### Fixed

- After a build that stopped early, `check` no longer reports "0 of 0 references verified": an `.aux` without the citations no longer hides the `.bib` entries, so all of them are checked.
- A cited key that the `.bbl` typeset is no longer reported as missing when one of the `.bib` files cannot be read (for example a shared bibliography that was not uploaded).
- A `findings` entry without a file no longer carries a `line`, as the shared finding schema says. `checks` still has it.
- paperlock findings link to paperlock's documentation instead of a rule page that does not exist, in `--json` `findings` and in SARIF.
- `findings` entries carry the hint as `fix_hint`, the name the shared format uses, next to `fix`.
- paperlock findings name files without a leading `./`, like every other finding, so annotations for a paper in a subfolder land on the file.

## [v0.6.0] - 2026-12-22

### Added

- `overfull lsp`, a language server: problems show in the editor when a file is opened or saved (#453).
- `overfull pack` warns when a file the build read is left out for its size (`file-too-large`) and when the sources are over 50 MB (`upload-too-large`); `--max-file-mb` and `--max-total-mb` set the limits (#462).
- In a project with a `paperlock.toml`, `overfull check` also runs `paperlock check` and shows its findings, so one command covers the numbers too. A `checks` list in `overfull.yml` needs `paperlock` added to it (#471).
- New venue rule `acm-front-matter`: under `acm-sigconf` (any profile that requires `acmart.cls`), reports a missing `\ccsdesc` or `\setcopyright` and `\ccsdesc`, `\acmDOI`, `\acmISBN` and `\acmConference` left at the template's sample text. A warning; set `leftovers: error` for camera-ready (#451).
- Property tests and a `cargo fuzz` target (`fuzz/`) for the BibTeX and TeX-to-text parsers, so odd input cannot crash a check (#455).

### Changed

- New website design: the home page shows your source, what the tool says about it and the fix, in white and dark green.

### Fixed

- `overfull check` reports an entry that has a real paper's exact title and none of its authors as a `mismatch` that names the authors and year, also for `@misc` entries. A near title no longer stands in for an exact one (#468).
- `overfull check` looks up several references at once, one request per index at a time (up to three to CrossRef with a `mailto`, as its polite pool allows, so long bibliographies finish much sooner), and says how far it got on stderr when that takes a while (#469).
- Before a first build, `overfull check` warns about cited keys that no `.bib` file defines, and a missing bibliography says that the references check needs the `.bib` file (#466).
- `overfull pack --verify` runs `pdflatex` until the references settle (two to five passes), so a paper that needs a third pass no longer gets `rerun-needed` (#470).
- With no `overfull.yml` and no venue detected, the terminal report sums up accessibility findings in one line instead of listing them (#465).
- A `%` after a `\\` line break is read as a comment when looking for the main file, the venue and the bibliography.
- `leftover-color` is a warning under the `arxiv` profile too, no longer an error: finished papers color text on purpose, and `overfull pack --verify` failed for most of them. `venue.leftovers: error` still makes it an error.
- `overfull build` and `diff` in a folder without a `.latexmkrc` now pick the engine the way `init --here` does (pdfLaTeX unless the sources ask for LuaLaTeX or XeLaTeX), not always LuaLaTeX. Papers written for pdfLaTeX (`\pdfoutput`, `\pdfcolorstack`) failed to build before.
- `draft-leftovers` no longer reports `lineno` in a venue's own `.sty` or `.cls` file (NeurIPS and ICLR styles switch it on in review mode), which made `overfull pack --verify` fail on every NeurIPS paper.
- Messages and `install.sh` no longer point to the removed Overfull Docker image; they name the TeX Live image or building from source.

## [v0.5.0] - 2026-12-16

Changes merged since v0.4.0, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- `node bench/refs/run.mjs` runs the reference benchmark against the `overfull` command and writes `bench/refs/results.json`; the accuracy page and README show the new run.

### Changed

- `overfull build` and `overfull diff` use the official `texlive/texlive` Docker image by default (set another with `build.image`, `--image` or `OVERFULL_IMAGE`). The template workflows install the CLI from the release inside that image.
- Stop shipping overfull-node.tgz with releases (#443)
- Do not flag TODO macro definitions (#441)
- Port the reference benchmark runner to the Rust command (#440)
- Fix open code-scanning alerts (#439)
- Remove evals, HALLMARK runner, usage metrics and design notes (#437)
- Remove Docker images, unpublished packaging and the paper workflow guide (#435)
- Dependency updates: "weekly" group.

### Removed

- The `overfull-node.tgz` release file and `packaging/` (the `npm/` launcher stays in the repository for tests).
- The Docker images, the Homebrew formula, the Scoop bucket, the Nix flake and the MCP Registry entry (`Formula/`, `bucket/`, `flake.nix`, `server.json`, `docker/`), the template Dev Containers, the "Paper workflow guide" page and `scripts/update-pins.mjs`.

### Fixed

- `placeholder-text` no longer flags the line that defines a `\TODO` or `\FIXME` macro (found on the ViT paper's sources).

## [v0.4.0] - 2026-12-15

Changes merged since v0.3.0, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- `overfull pack --flatten` inlines `\input` and `\include` into one main file (an `\include` gets `\clearpage` around it), `--manifest` writes `<archive>.manifest.json` with the size and SHA-256 of every file, and `pack` warns about an `unused-file`, a `missing-bbl` and an `absolute-path` in the sources. These were the features of the retired `shipout` packer.

### Changed

- The browser check on the website runs the Rust code of `overfull check` as WebAssembly, in a worker, instead of the TypeScript build: the same checks, rules and wording as the command line, PDFs read by the Rust PDF reader (pdf.js is no longer shipped), and online reference lookups through the same lookup code. The page loads about the same size.
- The GitHub Action is a composite action: it installs the `overfull` executable that matches its version and runs `overfull check` and `overfull pack`. Inputs and outputs are unchanged. It needs a Linux or macOS runner (on Windows, install `install.ps1` and run it in a step). The bundled Node 24 build in `action/dist` is gone.
- Docs and site: the pipeline is three tools (paperlock, overfull, proofback). The header strip, cards, footer, `pipeline` skill and README no longer mention the shared hub repository or shipout.

### Removed

- The release no longer builds or publishes Docker images, and the MCP Registry workflow is gone with them (the registry entry needed the image). Install the executable with `install.sh`, `install.ps1`, Homebrew, Scoop or Nix.
- The TypeScript build (`packages/core`, `packages/cli`, the bundled Action, the single-file `overfull.cjs`) and the tools that compared it with the Rust crates: the differential and fuzz runners, the golden capture scripts, the Node-based reference benchmark, rule benchmark and live source probes, and `OVERFULL_ENGINE=node` in the npm launcher. `tests/golden/` stays as recorded answers the crates must reproduce. The reference benchmark numbers on the accuracy page are those of v0.3.0 until a runner for the Rust command exists.

### Fixed

- The venue check reports no `anonymity-link` for an account made for the submission (`github.com/anonymous-cvpr/…`, `anon-2027`) and no `placeholder-text` for a definition that silences a note (`\newcommand{\todo}[1]{}`). The Rust code had missed both of these behaviours of the TypeScript build.

## [v0.3.0] - 2026-12-15

First release on the shared version line of the paper pipeline: overfull, proofback, paperlock and shipout are now released together as 0.3.0. The earlier 4.x numbers are retired (the entries below stay as history); nothing about the contract changes because of the new number.

### Changed

- Version line: `0.3.0` replaces `4.3.0` everywhere: the binary, `package.json` files, the Action, the MCP registry entry, `CITATION.cff` and the report `version` field. Action and image references move from `@v4` and `:4` to `@v0` and `:0`.
- The `overfull` binary that releases, `install.sh`, `install.ps1`, Homebrew, Scoop, Nix and the Docker images ship is now the Rust build (`crates/overfull-cli`), with an unchanged contract: commands, flags, exit codes, report formats and the `schema_version` stay as they were, which `scripts/contract.mjs`, the CLI goldens and a 16,820-run differential against the TypeScript build check. A `check` takes about 10 ms instead of 82 ms. The binary is about 16 MB (7 MB gzipped) and needs no Node.js; the images no longer carry Node.js; the installers replace the `overfull.cjs` and launcher of an earlier install. Release asset names are unchanged except that `overfull.cjs` is gone. Phase 8 of `docs/design/rust-rewrite.md`.

### Added

- Agent skill `pipeline`: which of paperlock, overfull, proofback and shipout to run, in what order, and how to read their findings. Synced into the templates.

- `npm/`: a thin Node launcher for the binary (`overfull-node.tgz` on each release, not on npm), with `OVERFULL_RUST_BIN` and `OVERFULL_ENGINE=node` (plus `OVERFULL_NODE_CLI`) to run the TypeScript build side by side until it is removed. `packaging/pack-npm.mjs` builds it; `scripts/test-npm-wrapper.sh` runs the contract test through it.

- Venue profiles `acl-rolling-review` and `emnlp-2026`: notes now record the ARR rules that anonymized supplements and repository links are required, download-tracking file hosts such as Dropbox are not allowed, and overlapping concurrent submissions must cite each other as "Anonymous (year). Title. Under review." Re-read on 2026-12-14.
- Site: the pipeline bar links the paper workflow guide next to the four tools. Part of #346.
- Site: one design system for all four tool sites (`site/pipeline.shared.css`, shared byte for byte): the same pipeline bar on top, header, sections, terminal, table and pipeline cards, one accent colour per tool, one shared theme choice across the four sites. Changing it needs all four repositories updated together; a check records its hash.

- `check --json` has a top-level `findings` array: every problem in the shared `paper-pipeline/finding/v1` shape (`tool`, `rule`, `severity`, `message`, `file`, `line`, `column`, `fix`, `docs_url`), in reading order, with a schema in `docs/schema/finding.v1.schema.json`. Additive; `checks` is unchanged. Part of #345.
- `overfull check --supplement <folder|zip>` (with `--supplement-max-mb` and `--supplement-author`): checks the supplementary
  archive for oversize, `.git` and cache entries, a missing README, and author names, emails or home paths in its files. Nothing
  changes without the flag. Closes #295.
- `reference-missing-venue-doi` (info, offline): reports an `article`, `inproceedings`, `conference` or `incollection` entry with no
  venue, or with no `doi` or `url`; preprint entries are skipped. Fourth slice of #195.

### Fixed

- Windows: the Rust binary understands drive paths (`D:\a\proj`, `D:/a/proj`) and backslashes, so `init`, report paths and the project-root checks work there (the release smoke test of the win-x64 binary failed with "leads outside the project through a symlink").
- Log parsing: with `-file-line-error`, a file path that TeX wrapped in the middle of a long directory name was cut off, so the
  error was attributed to a truncated file name. The wrapped path is joined again.

## [v4.3.0] - 2026-12-11

Changes merged since v4.2.0, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- `reference-inconsistent-venue` (info, offline): reports one venue spelled several ways across entries (`NeurIPS`, `NIPS`,
  `Advances in Neural Information Processing Systems`) for the common ML and NLP venues, and names the most common spelling.
  Third slice of #195.
- `reference-unprotected-acronym` (warning, offline): reports a `.bib` title with acronyms or mixed-case names such as `BERT` or
  `ImageNet` outside braces, which sentence-case bibliography styles lowercase. Second slice of #195.
- `reference-truncated-authors` (info, offline): reports an entry whose `author` field ends with `and others`, `et al.` or an
  ellipsis, with the fix to use the full list or `overfull cite`. First slice of #195.
- Venue profiles and `overfull.yml` (`venue.figures`) can set `minDpi`, `minTextPt` and `severity` (`warn`, `error`, `off`)
  for `low-resolution-image` and `figure-text-too-small`. Last slice of #193.
- `figure-text-too-small` (warning, output check): reports a PDF with three or more text items set below 5 pt,
  usually figure labels scaled down to the column width, with the smallest size and its page. Third slice of #193.
- `low-resolution-image` (warning, output check): reports raster figures that print below 150 dpi, read from
  `pdfimages -list` (poppler), with the lowest resolution, its page and size. Masks and tiny icons are ignored.
  Second slice of #193.
- `overfull pack` warns (`comment-author-name`) when an author's name, from `\author` or the git `user.name`, appears in a
  comment of a file it archives, since arXiv and supplementary archives publish comments. Quiet with `--strip-comments`.
  Last slice of #192.
- `anonymity-git-identity`: in an anonymous submission, reports the name from the project's git `user.name` or the owner of its
  git remote when it appears in the PDF metadata or page text (Refs #192).
- The HTML report is easier to use with a keyboard and a screen reader: the check table has a caption and links each check
  to its findings, each check's findings are a labelled region, and links and disclosures show a focus outline.
- `anonymity-pdfauthor-source` (error) and `anonymity-figure-filename` (warning): `pdfauthor` set to a name in `\hypersetup`,
  hyperref options or `\pdfinfo` (also through a macro), and figure files named after an author. Third slice of #192.
- `type3-font` (warning, output check): reports Type 3 fonts listed by `pdffonts`, which camera-ready portals
  (IEEE PDF eXpress, ACM) and several ML venues reject, with the matplotlib fix (`pdf.fonttype 42`). First slice of #193.
- `anonymity-image-metadata` (warning, double-blind profiles): reads PNG text chunks, JPEG EXIF and XMP, and the information
  and XMP of PDF figures in the project, and reports an Author, Artist, Copyright or `dc:creator` field or a
  home-directory path with a user name. Tool names alone are not reported. Second slice of #192.
- `anonymity-pdf-path` (warning, double-blind profiles): reports a home-directory path with a user name
  (`/home/jsmith/`, `/Users/jsmith/`, `C:\Users\jsmith\`) in the PDF's title, subject, keywords, creator,
  producer or page text. First slice of #192.
- A JSON Schema for the `check --json` report, `docs/schema/report.schema.json` (draft-07), for editors,
  CI validators and agents. A test validates every CLI golden report and a built one against it, so
  the schema and the output cannot drift apart.
- `overfull pack` (Refs #191): writes `overfull-pack.tar.gz` for an arXiv or camera-ready upload from
  the files the last build read (the `.fls` file), plus the generated `.bbl` as `<main>.bbl`. Build
  products, `.git`, unread files and files over 10 MB stay out, each with a reason; `--strip-comments`
  removes LaTeX comments; `--list` writes nothing. `--verify` (slice 2) unpacks the archive into a clean temp directory and compiles it with
  `pdflatex` twice, as arXiv does, with no `.git`, no build products and no network; a build
  that needs a file the archive left out exits 1 with the engine's error. Slice 3: after a good
  rebuild, `--verify` runs `check --profile arxiv` (output and venue checks, offline) on the rebuilt
  archive and prints the findings (`verify.check` in `--json`); a failing check exits 1, so what you
  upload is what was tested. Slice 4: the plan also warns (`warnings` in `--json`, `!` lines on stderr) about `\pdfoutput=1`
  outside the first five lines of the main file, files read under a different letter case than on disk, and
  names that differ only in case. Slice 5: the MCP server has a `pack` tool (plan with `listOnly`, or
  write `overfull-pack.tar.gz` in the project; it takes no output path and does not compile the
  archive), and the GitHub Action has `pack` and `pack-strip-comments` inputs and a `pack` output
  that write the archive after the check.
- Required sections and checklists (Refs #194): profile fields `requiredSections` and
  `checklist`, and rules `required-section-missing`, `checklist-missing` and
  `checklist-unfinished` (leftover `\answerTODO`, `\justificationTODO` or instruction block).
  `acl-rolling-review` and `emnlp-2026` require a Limitations section; `neurips-2026`
  requires the paper checklist.
- `icml-2026` and `icml-2027` warn (`required-section-missing`) when the paper has no Impact Statement
  section; the ICML call requires it at the end of the paper and exempts position papers.
- `venue.leftovers: warn | error | off` sets the severity of the leftover rules (`placeholder-text`,
  `leftover-color`, `draft-leftovers`). They are errors under arXiv profiles and warnings
  elsewhere by default (Refs #190).
- Venues: an `icml-2027` profile (8 pages, references, impact statement and appendices
  excluded, AI disclosure required, full-paper deadline 2027-01-22), read from the official
  call and `icml2027.sty`.
- `placeholder-text` (venue, warning, every profile): "Lorem ipsum" filler, `\lipsum`
  and `todonotes` notes (`\todo`, `\missingfigure`) left in the `.tex` sources outside
  comments. The first part of the leftover-marks idea in the issue tracker.
- `placeholder-text` also reports `TODO`, `FIXME` and `XXX` markers written in capitals
  (or as `\TODO`-style macros) in the sources. Second slice of the leftover-marks idea.
- `placeholder-text` also reads the PDF: filler or a capitalised `TODO`/`FIXME`/`XXX` marker that
  shows on a PDF page but is not in the scanned sources (a package, a generated file) is
  reported with its page number. Fifth slice of the leftover-marks idea.
- `leftover-color` (venue, warning, every profile): `\textcolor`/`\color` text in a plain primary
  color, `soul` (`\hl`, `\st`) and `changes` (`\added`, `\deleted`, `\replaced`) markup left in
  the sources. Third slice of the leftover-marks idea.
- `draft-leftovers` (venue, warning): a draft watermark (`draftwatermark`, `\SetWatermarkText`) in
  the sources under every profile, and `lineno` line numbers under the `arxiv` profile. Fourth
  slice of the leftover-marks idea.
- `venue.leftoversAllow` in `overfull.yml`: macros (`\todo`, `\hl`) and words (`XXX`, `red`) kept on
  purpose, so `placeholder-text`, `leftover-color` and `draft-leftovers` skip them. Sixth slice of
  the leftover-marks idea.

### Changed

- Add reference-inconsistent-venue: one venue spelled several ways (Refs #195) (#327)
- Rust: port reference hygiene helpers (truncated authors, unprotected acronyms) with differential fuzz (#326)
- Rust: port refs cache keys, freshness and SHA-256 (phase 4 slice 7) (#325)
- Add reference-unprotected-acronym: title capitals a sentence-case style would lowercase (Refs #195) (#324)
- Rust: port dblp SPARQL rows and CrossRef retraction reader (phase 4 slice 6) (#323)
- Add reference-truncated-authors: author list ends with others or et al (Refs #195) (#322)
- Tests: resolveDoi status handling, fetchDoiBibtex, malformed .aux labels (#321)
- docs: add Reports in CI guide page (#320)
- Rust phase 4: overfull-refs client readers (arxiv, europepmc, dblp, acl) with golden and fuzz (#319)
- Let venue profiles and overfull.yml set figure thresholds and severity (Refs #193) (#318)
- Add dev container for one-click contributor setup (#317)
- Warn when an ICML paper has no Impact Statement (#316)
- Rust phase 4: overfull-refs record readers (csl, openalex, semanticscholar) with golden and fuzz (#315)
- Fold the Missing $ closed by \include into its root error (#314)
- Rust phase 4: overfull-refs matcher (match.ts) with golden and fuzz (#313)
- Add figure-text-too-small: text below 5 pt from the PDF (Refs #193) (#312)
- automerge: leave claude/* PR heads to push-started CI (dispatch runs don't satisfy the required check) (#311)
- Add low-resolution-image check from pdfimages (Refs #193) (#301)
- Rust phase 4: overfull-refs identifier parsers and entry kinds (#305)
- automerge: merge as soon as a PR is opened or labelled after green CI (#303)
- Override css-what to 8.1.0 to clear three Dependabot alerts (#286)
- corpus: two ICLR paper projects (clean and anonymity slips) (#302)
- automerge: dispatch CI for heads that no workflow ran on (#299)
- log: never split a surrogate pair after the error position (#300)
- Tests: CLI io helpers and source-metadata edge cases (#292)
- Rust phase 4: overfull-refs text normalization and similarity (#282)
- pack: warn about author names in archived comments (Refs #192) (#298)
- test: action.yml inputs are read and outputs are set (#297)
- anonymity: git user name and remote owner in PDF (Refs #192) (#294)
- HTML report: keyboard and screen-reader navigation (#291)
- anonymity: pdfauthor in sources and author names in figure file names (Refs #192) (#289)
- Fix main CI: ML paper corpus test uses forward-slash paths on Windows (#288)
- Add type3-font output rule (Refs #193) (#283)
- label-agent: protect all of .github/, pin merged head (#285)
- Recorder: open no pull request when recordings shrink or the refs tests fail
- automerge: label the owner's claude/* pull requests once CI passed
- Restore the reference recordings from before the bad refresh (1c118b9)
- ml-paper-corpus test: portable path (fails on Windows)
- Refresh recorded reference-source answers
- automerge test: codeql.yml now has push path filters
- CI: run on branch pushes, not pull_request, so bot-opened PRs need no approval
- Rust phase 3: figure-missing-alt source scan in overfull-venue
- install-nightly: verify the downloaded install.sh by hash before running it (code scanning #101) (#277)
- Mirror open code-scanning alerts into an issue the agents can read
- Log parser: undefined citations without a page number (biblatex) (#271)
- automerge: sweep green labelled PRs every 3 hours (#267)
- Rust phase 3: anonymity-link check in overfull-venue (#263)
- anonymity-image-metadata: names and paths in figure metadata (Refs #192) (#261)
- AGENTS.md: rules for keeping parallel agent PRs conflict-free (#264)
- Add ML paper corpus and fix three false positives (#262)
- ci: cut billed minutes (#256)
- Package manifests for v4.2.0 (#254)
- Rust phase 3: layout-tampering check in overfull-venue
- pdf-fuzz: feed well-formed UTF-16 to both sides (lone surrogates crashed the Rust harness) (#255)
- Rust phase 3: arXiv packaging checks in overfull-venue (#253)
- Rust phase 3: anonymity checks in overfull-venue (#252)
- Rust phase 3: stale profile and past-edition limit checks in overfull-venue (#251)
- Rust phase 3: required sections, checklist and review-records checks in overfull-venue (#250)
- Rust phase 3: draft-leftovers and AI-use disclosure checks in overfull-venue (#248)
- Rust phase 3: page limit, paper size and text block checks in overfull-venue (#247)
- Rust phase 3: leftover, placeholder, aux and main-end checks (#246)
- docs: list the icml-2027 venue profile in the venues guide and start-paper skill (#245)
- Rust phase 3: LaTeX scanning layer in overfull-venue (#244)
- Rust phase 3: overfull-venue profiles, resolution and venue guess (#238)
- anonymity-pdf-path: home-directory user names in PDF metadata and text (Refs #192)
- Test the overfull mcp command: arguments, project lookup, serving a stream (#240)
- JSON Schema for the check --json report, validated against the CLI goldens (#239)
- pack: MCP tool and Action inputs (Refs #191) (#237)
- Rust phase 3: accessibility check in overfull-pdf (#231)
- pack: warn about \pdfoutput placement and letter-case problems (Refs #191) (#236)
- pack --verify: run check --profile arxiv on the rebuilt archive (Refs #191) (#234)
- Venue watcher: skip the next-edition prompt when that profile already exists (Refs #172) (#232)
- pack --verify: compile the archive in a clean temp dir (Refs #191) (#230)
- Add overfull pack: arXiv/camera-ready source archive (Refs #191) (#229)
- Add required sections and checklist checks for venue profiles (Refs #194) (#227)
- Add venue.leftovers to set the severity of the leftover rules (Refs #190) (#225)
- Fix clippy empty-assert lint in veraPDF test
- Add venue.leftoversAllow to keep chosen macros and words out of the leftover rules (#224)
- Port the veraPDF report parser to Rust (overfull-pdf)
- Port the PDF text checks to Rust (overfull-pdf) (#220)
- placeholder-text: name the PDF page where filler shows (Refs #190)
- Add draft-leftovers rule: draft watermarks and lineno for arXiv (#219)
- Run the Rust differential fuzz scripts in CI (#218)
- Report an automation pull request that is not mergeable instead of failing ci

### Fixed

- `placeholder-text` no longer reports the definition of a silenced `\todo` (`\newcommand{\todo}[1]{}`); its uses are still reported.
- The second `Missing $` that TeX prints when `\include`, `\clearpage` or a sectioning command closes a math mode opened by a stray `_` in an included file is folded into the first error instead of being reported as a separate error at the `\include` line (found with real pdfLaTeX logs).
- A log error whose source line is followed by text with an emoji or other character outside the Basic Multilingual Plane no longer
  gets a half character in `source.after` (found by the TypeScript and Rust differential fuzzer).
- Undefined citations and references are recognised when the warning has no page number, as biblatex writes
  it (`Package biblatex Warning: Citation 'key' undefined on input line 12.`).
- `layout-tampering` no longer reports the `10pt` or `11pt` class option the CVPR and ACL kits load
  themselves; only sizes below 10pt are reported.
- `anonymity-link` ignores GitHub and GitLab accounts made for the submission (`anonymous-cvpr`, `anon-2027`).
- `placeholder-text` and `leftover-color` skip the bodies of `verbatim`, `lstlisting`, `minted` and
  `comment` environments (a `# TODO` in a code listing is not a note).

## [v4.2.0] - 2026-12-07

Changes merged since v4.1.0, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- The build-log rules are scored per rule (recall and precision) on the recorded
  logs of `corpus/` with `node bench/rules/run.mjs`; the numbers and their limits are
  on the accuracy page, and the tests fail when they are out of date.
- `overfull fix --html` and `overfull check --html --with-fixes`: the HTML report gets a "Proposed fixes" section with the diffs `fix` would make. The MCP server has a read-only `fix_preview` tool with the same result as `overfull fix --json`; it cannot apply changes.
- `overfull fix`: shows, as a diff, the mechanical fixes for the build log's errors, and
  writes them with `--apply` (refused over uncommitted changes in Git; outside Git the
  originals are saved as `.orig`). The first fixers escape an `&` or `_` in running
  text; a `.bib` file is never touched. Design: `docs/design/fix-preview-and-report.md`.
- A guide shared with proofback, From draft to camera-ready: the browser check before
  you submit, proofback's app after the reviews, and how the two tools meet. The README
  and the home page lead with the Overleaf browser path.
- `reviewer-flagged-reference` (references, warning): an open note from proofback on a
  line that cites a reference overfull could not confirm, or on its `.bib` entry. It
  reads `.proofback/rounds/` and never prints reviewer text or names.
- Overfull is measured on HALLMARK, the public benchmark of citation
  hallucination detection (github.com/rpatrik96/hallmark, MIT): its `dev_public`
  split (501 valid and 618 hallucinated entries, pinned by commit and SHA-256),
  run monthly with the reference benchmark and shown on the accuracy page per
  tier and per hallucination type. `bench/hallmark/predictions.mjs` prints the
  answers in HALLMARK's format, so its own `hallmark evaluate` can score them.
- The MCP `check` tool declares its report's shape as an `outputSchema`, and pages
  through a long report: each `omitted` entry carries a `cursor`, and `check` with
  that cursor returns the next problems of that rule with a `page` object
  (`from`, `to`, `of`, `next`). Statuses and counts stay those of the whole run.
- A threat model page: each way an invented or wrong reference can reach a paper
  (an agent's file tools, the shell, a self-vouched or forged entry, a commit that
  skips the hook, a repository that ships its own cache), which layer stops it,
  which only shows it, and what nothing stops.
- A release policy in MAINTAINING.md (at most one minor release a month, no major
  release before 2027-06) and a test that holds the v4 contract to additions only:
  rule ids, check ids, commands, exit codes, MCP tools and their arguments, and the
  Action's inputs and outputs, against a baseline written at 4.1.0.
- The templates' CI workflow and the one `init --here --ci` writes keep reference
  lookups between runs: they restore the lookup cache on every run and save it only
  from pushes to the default branch, so a pull request re-checks only the entries
  that are new or changed since, and cannot change what later runs reuse. The
  Action guide's cache recipe now does the same.
- `overfull guard --after`, a hook that runs after every tool call of Claude Code,
  Gemini CLI or Codex, closes the shell gap of the agent guard: a `.bib` entry that a
  shell command, a script or a download wrote (`cat >> refs.bib`), and that no
  `overfull cite` added, is reported to the agent once by file, line and key, with
  what to do. It compares the `.bib` files with a snapshot kept in the user cache,
  reads a file only when its size or time changed, and takes about 0.1 s. The kit's
  hook settings and the Claude Code plugin add it; `init --here --agents` merges it
  into existing settings.
- `overfull check --rule <id>` shows only the problems of that rule (repeat it or use
  commas for several); the others are counted in `checks[].omitted`, and the status
  and exit code still include them. In the terminal, a rule with more than 20
  problems in a check now shows its first 10 and a line such as
  `… 1594 more undefined-reference in output (--rule undefined-reference)`, so a
  draft with hundreds of undefined references no longer buries everything else.
  `--verbose`, `--rule` and `--max-problems` show them all as asked; JSON, SARIF and
  the other formats are unchanged.
- In CI, a run whose reference lookups have no contact e-mail and no OpenAlex key
  adds an info note, `refs-no-contact`: shared runners are rate-limited, and CrossRef
  refuses some of those requests. The templates' workflow and the one
  `init --here --ci` writes pass `OVERFULL_MAILTO` from a repository variable and
  `OPENALEX_API_KEY` from a secret to `overfull check`; either can stay unset.
- The browser check detects the venue from the uploaded sources, as `overfull check`
  does without `overfull.yml`: "Detect from the files" is the profile menu's new
  default, and the venue it found is named under the menu (`Detected: ICLR 2027 (the
  project uses a style file of the "iclr-2027" venue)`). When a `.bib` is checked
  alone, the result's stamp and status line are about the references
  (`References: corrections`) instead of "Partly proofed: no PDF".

- `overfull guard --staged` and the Markdown report (the Action's job summary) list
  the entries that pass on `note = {overfull: author-provided}` alone, in one line:
  "Vouched for by the author, not verified (2): `smith2020` (refs.bib:12), …". An
  agent can write that note through the shell; now a person sees each one.

### Changed

- The agent kit's always-loaded text is 42% shorter (1,795 to 1,039 words with
  Claude Code): `AGENTS.md` keeps the check loop and states its guardrails
  positively (references only from `overfull cite`, claims from `notes/` or the
  author, the venue's rules only on the author's word, the PDF kept accessible, the
  build kept as it is), and the ten skill descriptions are at most 40 words. It now
  says that where `overfull explain` suggests `note = {overfull: …}` (advice for the
  author), the agent asks the author instead. The skills' steps are unchanged. A test
  holds every skill's frontmatter to valid YAML, its folder's name and 40 words.
- `install.sh` installs `overfull.cjs` (2.6 MB) and a two-line launcher when Node.js
  22 or newer is on `PATH`, instead of the 50 MB executable that carries its own
  Node.js: about a second to install. Without Node.js, with an older one, or with
  `OVERFULL_NATIVE=1`, it installs the executable as before (and removes an
  `overfull.cjs` left by an earlier install). With Node.js it also works where there
  is no native build (FreeBSD, Linux on RISC-V). If Node.js later goes missing, the
  launcher says what to do. `install.ps1` still installs the executable. The docs
  and installer messages said `overfull.cjs` needs Node.js 26; it runs with 22 or
  newer, as CI checks.
- `overfull cite arXiv:<id>` writes the published version of a conference paper
  whose arXiv record names no DOI (NeurIPS, ICLR, ICML and most others): it searches
  CrossRef, DBLP and the other indexes (not arXiv) by title and first author for a
  journal or proceedings paper with the same title and an author in common, and
  keeps the arXiv id in `eprint`. `cite arXiv:1706.03762` now writes
  `@inproceedings{vaswani2017attention, booktitle = {Advances in Neural Information
  Processing Systems}, eprint = {1706.03762}, …}` instead of `@misc`, and the title
  query gives the same entry, `eprint` included. A title query that matches a
  preprint first also writes its published version. DBLP's short venue names are
  written in full (`NIPS`, `ICLR`, `J. Mach. Learn. Res.` and 32 others), and DBLP's
  copy of an arXiv preprint now carries its arXiv id.
- The website's home page leads with what Overfull is for: "Catch invented
  references before the venue does." The main button, now "Check your references",
  sits right under the heading, above the fold on a phone, and the page is 40%
  shorter on a phone (10,467 to about 6,200 px). Three paths (on Overleaf, with a
  coding agent, building locally) replace "Three ways to work", the template list
  and the install steps; the agent session example moved to the agent guide. The
  terminal example shows its final frame on narrow screens and with reduced motion
  instead of starting as an empty panel. The guide's start page has the same three
  paths.
- Title lookups ask CrossRef first, and dblp only about the entries CrossRef did not
  find. dblp's SPARQL service (used while its search API is behind a bot wall) takes
  one query a second and two per title. In the live benchmark this cut dblp queries
  by 27% (186 to 135) and the run from 260 to 243 seconds, with the same results on
  every entry.
- **A real title with the wrong authors is a metadata mismatch, not "ambiguous".**
  When the indexes know the entry's title only from a work by other authors and
  from another year, a title of six words or more gets one more CrossRef query,
  for the title and the entry's authors. If no record with this title lists any of
  them, the entry is `reference-metadata-mismatch` (warning), naming the work that
  has the title; if the query finds the entry's own record, that record decides.
  Short titles, which unrelated works often share, stay `reference-ambiguous`. On
  the benchmark, wrong-metadata detection rose from 6 to 21 of 30, with no false
  mismatch on the 124 real entries; the published numbers are updated.

- **The venue check no longer passes when there is nothing to check.** Under a profile
  that sets no venue rule (`generic`, `thesis`: no page limit, paper size, anonymity,
  disclosure or style file), it is now skipped with the reason "The Generic profile
  sets no page limit, paper size, anonymity, disclosure or style file to check: choose
  a venue profile", in the terminal, JSON and the browser alike. A run whose only
  passing check was that venue check is now `NOTHING CHECKED` instead of
  `INCOMPLETE`; the exit code (1) is the same.

- **`check` without `overfull.yml` checks the paper against its venue.** It used the
  `generic` profile, which checks almost nothing, so an ICLR paper without its AI-use
  statement passed. It now assumes the profile `init --here` would choose: the venue
  whose style or class file the project uses, `thesis` for a report-like class with
  chapters, else `generic`. The stderr line says which and why
  (`profile iclr-2027 (the project uses a style file of the "iclr-2027" venue)`), and
  the JSON `assumed` object gains `profileHow`. `--profile` and `overfull.yml` still
  decide when given.

- **`anonymity-link` reports the authors' links, not every repository.** A
  double-blind paper that linked to `github.com/pytorch/pytorch` or
  `github.com/huggingface/transformers` got a warning for each. A link is now
  reported when its owner owns the project's git remote (read from `.git/config`;
  no git command runs), looks like an author's name (`\author`, even when the
  venue class hides it, or the PDF metadata), or when the text calls it the
  authors' own ("our code", "we release"). Each warning says which. With no git
  remote and no names to compare with, every such link is still reported.
- A page limit over a past edition's limit is a warning, not an error. Thirty days
  after a profile's deadline (the `venue-profile-stale` note), `page-limit-exceeded`
  says which edition the limit is from and to check the current call; the next
  edition may allow more. Paper size, anonymity and style-file rules keep their
  severity.
- The Markdown report (`--markdown`, the Action's job summary) lists the first 20
  problems of each rule and stops before 900 KB: GitHub shows nothing of a job
  summary over 1 MiB, and a thesis draft already gave 630 KB. It says how many items
  it left out and where they all are: the HTML, JSON or SARIF file the same run
  writes, or the Action's JSON report.
- feat: HTML Proposed fixes section and read-only fix_preview MCP tool
- fix: read sources through an open handle without following symlinks
- feat: overfull fix shows, then writes, mechanical fixes for build errors
- ci: nightly test of the published install script on Linux (#183)
- Flag references that a reviewer note points at; add shared draft-to-camera-ready guide (#184)
- docs: design for overfull fix preview and HTML report
- style: format with biome
- ci: label Dependabot PRs from automerge.yml, drop the pull_request_target workflow
- release: build the Intel macOS executable on an Apple Silicon runner
- Check that docs/interop.md matches proofback's copy
- Venue watcher: ignore page chrome; accept read venue pages
- Package manifests for v4.1.0 (#173)
- Publish the first complete HALLMARK run
- Drop a condition that is always false in the Markdown size limit
- MCP check: declare an outputSchema and page through a rule with a cursor
- Add a threat model page for the agent guard and the reference check
- Keep the Markdown report under GitHub's 1 MiB job-summary limit
- Stop a slow arXiv batch from taking arXiv out for the whole check
- HALLMARK: count the entries an index was skipped for, not just its requests
- Leave a possibly retitled arXiv paper undecided when arXiv cannot answer
- HALLMARK: an index refused for at most 1% of entries is not an outage
- Stop flagging retitled arXiv papers and titles with math as wrong
- Ask the OS for the Windows install test's server port
- Keep the HALLMARK split off disk and print predictions from results.json
- Measure the reference check on HALLMARK, the public benchmark
- dblp venue names: drop the volume suffix without a backtracking regex
- Agent kit: shorter AGENTS.md and skill descriptions, same guardrails
- install.sh: install the 2.6 MB overfull.cjs when Node.js 22+ is on PATH
- cite: write the published version of an arXiv preprint that names no DOI
- Release policy, and a test that keeps the v4 contract to additions
- guard --after: open .bib files without following links; plain names only
- Lead the home page with references; three paths to start
- Ask dblp only about entries CrossRef did not find
- Keep reference lookups between CI runs in the generated workflows
- Report .bib entries written through the shell (guard --after)
- References: settle shared titles with one author query; list vouched entries
- Read \documentclass and \usepackage in linear time
- Fix the two CodeQL alerts in the link check, rebuild the Action
- Venue: detect it in the browser, never pass with no venue rules
- Docs: say what is deterministic and what depends on the indexes
- CI lookups without a contact e-mail: say so, and pass one in the workflows
- check --rule; the terminal shows the first 10 of a rule repeated 20+ times
- check without overfull.yml: assume the venue of the style file
- Page limit: a past edition's limit is a warning
- anonymity-link: report the authors' links, not every repository
- Dependency updates: softprops/action-gh-release, weekly group.

### Fixed

- A slow arXiv batch no longer takes arXiv out for the whole check. arXiv took 15
  to 45 s to answer a batch of 50 ids (or answered 503); the batch timed out after
  4 s and, with its retry, counted as two failures, so the circuit breaker skipped
  arXiv for every entry and arXiv ids were checked only through OpenAlex and
  doi.org. A batch now waits as long as asking for its ids one by one would take
  (at most a minute), is not retried, and its failure does not count: the ids are
  then asked one by one as before.
- Four correct references in HALLMARK's valid set were reported as wrong; each
  kind is fixed:
  - A paper retitled on arXiv after the version the entry cites is no longer
    "another work". When the newest title differs, the check asks arXiv for the
    version the entry names (`…v1` in its `url` or `eprint`), or else v1 and the
    one before the newest. A match verifies the entry, noting the current title.
    When arXiv cannot answer (OpenAlex and doi.org know only the newest title) and
    the record has the entry's authors, the entry is left undecided
    (`reference-lookup-failed`, naming the current title) instead of called
    another work.
  - TeX math in an index's title is read as TeX (Springer keeps
    `$${\mathrm{…}}$$` in its metadata), and with math in the entry's title the
    words outside it are compared too, so CrossRef writing `$\varepsilon$` as
    "e" is not a different title.
- The venue watcher ignores page chrome when it compares an official page with the
  text last read: cookie banners and short menu-like lines that name no rule no
  longer open a "Venue profiles need a look" issue.
- A weekly check (and one on every pull request that touches it) that `docs/interop.md`
  is the same file as proofback's copy, so the two tools' shared specification
  cannot drift when only one repository gets a change.

## [v4.1.0] - 2026-12-04

Changes merged since v4.0.1, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- Overfull is listed in the official [MCP Registry](https://registry.modelcontextprotocol.io/)
  as `io.github.Amet13/overfull` (the check image running `overfull mcp`). A daily
  workflow lists each release about a day after it is out; nobody has to start it.

- The reference benchmark reports each rate per lookup path, identifier or title
  only, and counts `reference-ambiguous` warnings per class. The README shows the
  title-only numbers, where the misses are: 2 of 40 real works not found and 5 of 40
  undecided, against 0 of 84 with an identifier. A run in which an index failed every
  request is now partial (and not published), like a `--limit` run; the published
  2026-12-04 results gained these fields from their own inputs, with no new lookups.

- `overfull check --max-problems N` shows at most `N` problems of each rule, and says
  how many more there are (`checks[].omitted` in JSON, a closing line in the terminal
  and Markdown). The status, counts and exit code still include every problem. A
  thesis draft gave a 1.5 MB JSON report (1,604 undefined references), more than an
  agent can read; the project `AGENTS.md` now runs `check --json --max-problems 20`.

### Changed

- The MCP `check` tool returns at most 20 problems of each rule and leaves out
  `evidence` (raw log lines and .bib entries); `maxProblems: 0` returns every problem.

- **New rule `reference-ambiguous` (warning).** When an index has a work with the
  entry's title but other authors or another year, and no index found the entry, the
  check said "could not be checked" as an info note, so the run passed. In the live
  benchmark 22 of the 30 entries with wrong authors or year ended there, and none of
  the 124 real entries did. It is now a warning that names the other work. A real
  paper with a common title and no DOI can still land here when dblp is unreachable;
  add its DOI or arXiv id. The other outcomes of `reference-unverifiable` are
  unchanged.

- **Page limits without `\label{overfull:main-end}` no longer count every page.** A
  NeurIPS-style paper with 9 pages of main text plus references and an appendix
  failed its 9-page limit when the label was missing. The venue check now finds where
  the main text ends, from the first References, Bibliography or appendix heading in
  the PDF text or the `.aux` table of contents, and counts up to it (with the
  `page-limit-label-missing` warning, which says where it counted to). When nothing
  tells where the main text ends, the warning is all it reports, never an error over
  the total. `overfull init --here` prints the label line to add when the detected
  venue counts only the main text.

- **A check that never saw the document no longer says PASS.** When the build, output
  and accessibility checks that were asked for are all skipped (no log and no PDF yet)
  and other checks ran, the report status is the new `incomplete` (headline
  `INCOMPLETE`, with the reason) and `check` exits with 1, as it does for `skipped`.
  A failure elsewhere still reads `fail`. Before, an unbuilt project printed PASS and
  exited 0. To check only the sources, ask for those checks:
  `overfull check --checks references,venue` (Action: `checks: references,venue`).
  JSON readers: `status` has one more value; read an unknown one as not a pass.

- The `AGENTS.md` that projects get tells agents never to run `npx overfull` or
  `npm install overfull`. Overfull is not on npm and will not be, so a package of
  that name there is someone else's code; the install guide and `SECURITY.md` say
  so too. A test keeps every guide, skill, template and manifest in the repository
  from suggesting either.
- MCP Registry: list each release on a daily schedule
- docs-no-npm test: compare repository paths with / separators
- Agents: never npx overfull; Overfull stays off npm
- Page limit: read the .aux table of contents line by line
- Benchmark: rates per lookup path, ambiguous counts, partial on dark sources
- check --max-problems: bounded reports for agents; MCP check caps by default
- References: reference-ambiguous warning for a title shared with other works
- Page limit: find where the main text ends when the end label is missing
- Report status incomplete: an unbuilt project no longer says PASS
- Project walk: never hide the paper behind a big folder
- Agent files: exit code 70 for internal errors, drift test for exit codes
- Enforce engineering principles with checks, split the longest functions
- Benchmark results (2026-12-04) (#167)
- Package manifests for v4.0.1 (#166)

### Fixed

- A project folder with a big Python environment or data folder no longer hides the
  paper from the venue checks. The file walk stopped after 5000 files in name order,
  so a `.venv` (which sorts before `main.tex`) could use them all up: no source was
  read and the check passed. Python environments (any folder with a `pyvenv.cfg`)
  and tool caches are now skipped, the walk reads the folders nearest the top first,
  and when it stops early (past 20000 files and folders) the venue check warns
  (`project-files-truncated`).
- The `AGENTS.md` that projects get said exit code 2 meant "usage or internal error";
  since 4.0 an internal error is 70. It now names 70, and `overfull check --help` and
  `overfull build --help` list it too. A test holds every statement of exit codes (help,
  agent files, skills, guide) to the table in the CLI reference. The Beamer note, left
  over from the removed slides template, is gone from `AGENTS.md`.

## [v4.0.1] - 2026-12-02

Changes merged since v4.0.0, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Changed

- CI runs only the jobs a change can affect, on pull requests and on pushes to `main`
  alike: a README or guide change runs lint, the Linux tests and the website, not the
  images, the corpus or the other systems. macOS unit tests run in the weekly
  scheduled run only; releases still build and run the macOS executables.
- Usage counts (2026-12) (#164)
- Update pinned tools (#163)
- Remove the internal decision record
- ci-changes test: read ci.yml with readFileSync, not cat
- Cleanup and faster tests
- CI: run only what a change affects; macOS weekly only
- Remove badges from README
- Package manifests for v4.0.0

## [v4.0.0] - 2026-12-01

A major release: two breaking changes announced in 3.3.0. Workflows that use
`amet13/overfull@v3` or the `:3` images keep working and stay on the last 3.x.

### Changed

- **Breaking:** an internal error exits with `70` (`EX_SOFTWARE`) instead of `2`;
  `2` is now a usage error only (Interop v1 with proofback). Under `--json` the
  error object is unchanged. `guard --staged` outside a git repository or without
  git is a usage error (`2`).
- **Breaking:** the Action is `amet13/overfull@v4` and the images are
  `ghcr.io/amet13/overfull:4-slim` and `:4-check`. The templates, `overfull build`,
  `overfull init --here` and the docs use them.
- Dependabot opens one weekly pull request for npm, GitHub Actions and Docker
  together (a multi-ecosystem group) instead of one per ecosystem. It merges itself
  when it holds only patch, minor and digest updates; a week with a major update
  waits for a person.

### Removed

- **Breaking:** the full TeX Live image. There is no `:4` image; use `:4-slim`, which
  installs missing packages on demand. The last full image, `:3`, stays in the
  registry without updates. The `-medium` tags (another name for slim) are gone too.

## [v3.3.0] - 2026-12-01

Changes merged since v3.2.0, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- Interop v1 with proofback (`docs/interop.md`): the location object gains
  `column`, `end_line` and `end_column` (code points, `end_column` exclusive),
  filled by `anonymity-link` and `figure-missing-alt` on a `tikzpicture`; SARIF
  regions carry them. Every `--json` object starts with `tool`, `version` and
  `schema_version` (1).
- Venue: new rule `review-records-in-source` reports `.proofback/`,
  `notes/reviews.md`, `notes/response.md` and `*-answered.pdf` under `arxiv` and
  anonymous profiles (an error when a proofback round names its reviewers). Never
  prints reviewer text. `venue.reviewRecords: ignore` turns it off. Also in the
  browser check.
- PDF findings get a source file and line when a SyncTeX file is there and
  proofback is installed (optional dependency, `proofback-node.tgz` 0.3.0);
  otherwise one `pdf-source-unlocated` note. `overfull check --synctex <file>`;
  `overfull build` passes `-synctex=1`.
- Skill `respond-to-reviewers`: uses proofback for import, tracking and the letter
  when it is available, and asks before git keeps the review record.

- Reference check: the first measured benchmark run (`bench/refs/results.json`). The
  accuracy page shows each class, the undecided entries, the time per entry and the
  indexes that answered; `README.md` and the home page show the false "not found"
  rate and the detection rate, generated from the same file
  (`node bench/refs/headline.mjs`).
- Site: every page's footer links to proofback, the tool for the stage after review:
  "Before you submit: overfull. After they read it: proofback."

### Changed

- `overfull init --here` writes a Makefile and workflow that build with
  `overfull build` in `ghcr.io/amet13/overfull:3-slim` (missing packages are
  installed on demand) instead of plain `latexmk` in the full `:3` image.
- CI runs the corpus on the pinned TeX Live image directly instead of building the
  full Overfull image for it.
- One product description: "Preflight for the paper you already have." in
  `README.md`, the home page, the social card and the plugin manifests. `README.md`
  has a Related section about proofback and lists the templates after the commands;
  the guide has "After the review" (Compare) and a FAQ entry about reviewers' PDFs.
- Site: the status colours, the focus ring and the `--mono`/`--tex` fonts come from
  `tokens.shared.css`, shared byte for byte with proofback. Links, active navigation
  and emphasis use the black slug instead of red; red is only for errors and failing
  examples. The wordmark (also the favicon and the social card) is the lowercase name
  and a square of 0.45em.

- Automation: the watchdog sweep runs every six hours instead of hourly; a reference
  source is reported only after two failed weekly runs in a row; an `automerge` pull
  request that adds a pre-release version to `pnpm-lock.yaml` is not merged and gets a
  comment that names the versions. `MAINTAINING.md` says why each schedule exists.
- Remove the slides template, build init --here projects in the slim image, run the corpus without the full image
- Keep locator errors and reviewer text out of outputs
- Accept decision 0001 and link its follow-up issues
- Site: keep the home page meta description under 155 characters
- Work with proofback: interop spec, review-records rule, skill, source locator
- Hold a benchmark run with a switched-off index for a person
- Present overfull with proofback: one description, shared design base, measured numbers
- Fix the site check on main and make the automation quieter
- Package manifests for v3.2.0
- Dependency updates: github-actions group, npm group.

### Deprecated

- The full image `ghcr.io/amet13/overfull:3` (all of TeX Live) is the last of its
  kind: v4 has only `-slim` and `-check`. `:3` stays available and updated for the
  rest of 3.x. Use `:3-slim` now; it installs missing packages on demand.

### Removed

- The `slides` template. `overfull init slides` says where its last version is
  (the v3.2.0 tag). Beamer slides cannot be tagged, so it was the one template that
  failed the accessibility check.

### Fixed

- Site: `pnpm --filter site check` failed with "this.bridge.setLastError is not a
  function" after a lock file update brought in `@emnapi/runtime` 2.0.0-beta.2. The
  site resolves `@emnapi/*` 1.11.3 again.

## [v3.2.0] - 2026-11-25

Changes merged since v3.1.2, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- `OVERFULL_NO_DOCKER=1` makes Overfull act as if Docker were absent (no image checks or Docker fallbacks)
- `overfull check --project-cache` and `OVERFULL_REFS_CACHE=project` keep the reference cache in `.overfull/cache/`
- References: `overfull init` offers to set `references.mailto` from your git
  e-mail (only after you answer yes), for CrossRef's polite pool.
- References: when doi.org or arXiv cannot answer, OpenAlex is asked for the
  record of that one DOI or arXiv id (no search budget used).
- References: a retraction check that fails part way keeps what it found and
  says so (`reference-retraction-unchecked`, info).
- Slim image: latexdiff (`overfull diff`), XeLaTeX, the venue classes (IEEEtran, acmart, llncs, elsarticle, REVTeX), common packages (enumitem, multirow, titlesec, algorithm2e, tcolorbox, newtx, glossaries and more) and the Fira, Inconsolata and Libertine fonts
- `overfull build --engine docker` installs missing packages on demand with the slim image too
- CI: time a non-root LaTeX start, check the slim image offline, and run `overfull diff` in it
- Commands run from a subfolder use the nearest `overfull.yml` above (up to the Git root) and say `Using ../overfull.yml.`
- `overfull mcp --allow-build` adds a `build` tool (only for projects you trust: `latexmk` runs the project's `.latexmkrc`).
- `overfull init --yes` asks nothing and takes the defaults.
- Venue: new rule `arxiv-bbl-version` warns when a shipped biblatex `.bbl` has a
  format arXiv's TeX Live cannot read (TeX Live 2025, the default, reads 3.3).
- Venue profiles: `anonymizedByClass` names a class that prints "Anonymous" itself
  in review mode (NeurIPS, ICML, ICLR, AAAI, CVPR, ECCV, AISTATS, ACL/ARR, EMNLP, acmart).
- Corpus cases for no-line-to-end, hyperref-error, command-already-defined,
  unknown-package-option, bibliography-stale, float-too-large and font-feature-missing.
- Browser check: the twelve venue profiles, and the `profile:` of an
  `overfull.yml` in a dropped .zip or folder ("Profile from overfull.yml").
- Browser check: files picked or dropped one by one have the .zip limits (50 MB
  each, 200 MB in all); a larger build log keeps its first and last 8 MB.
- Site: an "Install the command" link in the home page hero.
- Paper template: `\PaperAnonymoustrue` in `metadata.tex` hides authors, affiliations, e-mail, the PDF author and the acknowledgments for double-blind review; `\PaperCameraReadytrue` for the final version; Limitations and Acknowledgments sections; theorem, proof and algorithm examples that pass veraPDF.
- Thesis template: front matter with roman page numbers (declaration of originality, acknowledgments, AI-use statement, contents, lists of figures and tables), and `\appendixsection{Title}`, which letters itself.
- Slides template: references (biblatex, `make cite`) and the basic accessibility rules (title, language, alt text) as warnings.
- Templates: `make cite ARGS=...`, `make explain RULE=...`, `make doctor` and `make check ARGS=...`, so an agent with only Docker can follow the loop; a `.pre-commit-config.yaml` with the `overfull guard --staged` hook.
- Install with Homebrew (`brew tap amet13/overfull https://github.com/Amet13/overfull`), Scoop (`scoop bucket add overfull https://github.com/Amet13/overfull`) or Nix (`nix run github:Amet13/overfull`): this repository is the tap, the bucket and the flake, updated by a pull request after each release.
- `server.json` for the official MCP Registry (`io.github.Amet13/overfull`, the check-only image running `overfull mcp`), the matching label on the check image, and a manual `mcp-registry` workflow that publishes it with GitHub OIDC (no account, no secret).
- A monthly `usage` maintenance task records public counts (release downloads, stars, forks, code-search counts of `amet13/overfull@` workflows and `x-overfull` .bib files) in `metrics/usage.json`. No telemetry.
- `overfull check --gcc` (and `--write gcc=file`) prints `file:line:col: error|warning|note: message [rule]`, which editors read without an extension.
- `overfull init --here --vscode` writes `.vscode/tasks.json`: an `overfull check` task whose problems show in VS Code's Problems panel. Opt-in, not part of `--all`.
- `start-paper` skill: the venue ids and how to move to a venue's style kit (official class unchanged, paper size, and building without tagging for IEEEtran and llncs).
- A root `AGENTS.md` for agents working on this repository.
- Venue profiles: an optional `deadline` (the edition's full-paper submission
  deadline, filled in for the eight yearly profiles from their calls for papers);
  more than 30 days after it, `venue-profile-stale` says the profile is for a past edition.

### Changed

- Docs: the migration page for the old project is gone, and the changelog starts at v3.0.0
- Website: laid out like a paper: numbered sections instead of capitalised labels, booktabs rules on tables, no window chrome, coloured side stripes or rotated stamps
- Docs: "How it compares" covers Overleaf's built-in Citation Reviewer, and the
  Overleaf page tells you to download the PDF and log from "Logs and output
  files" for the browser check.
- Node.js 22 or newer is enough (`engines` was `>=26`; nothing needed it). CI also
  runs the unit tests and the single-file `overfull.cjs` on Node 22 and 24, and
  `overfull doctor` accepts Node 22.
- `scripts/corpus.mjs` compiles in the TeX Live image `docker/Dockerfile` pins
  instead of a second, older pin; `--print-image` shows it.
- Repository: `.gitattributes` keeps LF line endings and marks `action/dist`, the
  generated venue module and the recorded HTTP fixtures as generated.
- Releases: the automatic release is a minor version when `[Unreleased]` has
  `### Added` entries (a patch otherwise), its section is dated and keeps one
  heading of each kind, and dependency bumps are folded into one line. The
  changelog is linted like the other Markdown files.
- References: requests to CrossRef are spaced (one at a time, about 1.1 s apart
  without `mailto`; three at a time, about 0.35 s apart with it).
- References: the title-search cache key includes the first author sent to
  CrossRef, so entries with the same title and other authors no longer share an
  answer.
- The default Docker image is `ghcr.io/amet13/overfull:3-slim` (the full image is `:3`); `build.image` still overrides it
- veraPDF in the images is the command line only (no GUI), and the check image reuses its heavy layer across releases
- Images: `edge` and `sha-*` are published only once CI passed on that commit
- Images: the full, slim and check images each have their own title and description, the authors label is no longer the TeX Live base image's, and release images carry their version
- CI: the watchdog also checks the runs the automation starts itself (hourly) and restarts runs stuck in the queue; automation pull requests behind `main` are brought up to date before they merge
- `overfull init` and `adopt` ask only when stdin and stdout are both terminals; the end of input counts as no, and a run that asks nothing says what it wrote.
- `overfull diff` exits 1 for an incomplete diff PDF with or without `--json`; in a repository with one commit it compares uncommitted changes with `HEAD`.
- `overfull doctor` marks an invalid config, or a missing `--config` file, with ✕ and exits 1; `--json` adds `configValid`.
- `overfull pages --dpi` is at most 600, `--pdf` must be inside the project, and the default PDF is read from `build.outDir`.
- MCP: without `--allow-build`, the instructions, the `check` description and skip reasons say that a person must build first; tool errors no longer ask the client to run CLI commands.
- Venue: `arxiv-missing-bbl` no longer says arXiv does not run Biber; it warns only when
  neither the `.bib` files nor `<main>.bbl` are in the project. `arxiv-unsupported-engine`
  says arXiv compiles with pdfLaTeX or XeLaTeX.
- Reports: every format lists problems in one order, and Markdown renders `code` in
  messages like HTML (only matched backtick pairs).
- Browser check: says it runs most of the checks of `overfull check`, and what
  only the CLI does (build, veraPDF, arXiv and DBLP); the privacy note lists what
  goes to doi.org, CrossRef, DataCite and OpenAlex; Overleaf users are told to
  add the PDF and log, which the source zip lacks.
- Browser check: after a run you start, focus moves to the report heading, and on
  phones the report scrolls into view.
- References: when arXiv may not be asked (the browser check), an arXiv id is
  looked up by its DataCite DOI at doi.org first, then at OpenAlex.
- Site: the theme toggle keeps one label ("Dark theme") and shows its state with
  `aria-pressed`; shorter page descriptions.
- Guard hook: removing whole `.bib` entries is allowed (adding or changing one is still blocked), and the hook does nothing outside a project with `overfull.yml`. Without `overfull` on `PATH`, the hook and the git pre-commit hook say that they could not check.
- Templates use `ghcr.io/amet13/overfull:3-slim` (the image their CI uses) in `overfull.yml`, the Makefile and the Dev Container; `make build` runs `overfull build`.
- Template workflow renamed to `.github/workflows/preflight.yml` (also what `init --here --ci` writes): the preflight runs before the arXiv build, the arXiv build is checked with `--profile arxiv`, and the PR diff also runs after a failed check.
- arXiv guidance in the templates and skills: arXiv runs Biber itself on the uploaded `.bib` (TeX Live 2025, no TeX Live 2026 yet); ship a `.bbl` only when `arxiv-bbl-version` accepts it; `make arxiv` keeps `paper.pdf`.
- Agent instructions: `--engine docker` only for a missing package, `\DocumentMetadata` before `\documentclass`, the PDF standard stays, and the Beamer exception is written down.
- Images: the TeX images install Debian packages from snapshot.debian.org at a
  pinned date (`DEBIAN_SNAPSHOT`, moved by `scripts/update-pins.mjs` with the base
  digests), and check the Microsoft core fonts against their SHA-256 before installing
  them, so a rebuild gives the same packages and a SourceForge outage fails loudly.
- Check image: veraPDF runs on a jlink'd OpenJDK 25 with only the modules it needs
  (the same Java version as the TeX images) instead of Debian's OpenJDK 21 JRE, and
  without veraPDF's GUI jar: 229 MB to 178 MB compressed content.
- CI: the image jobs in `ci.yml` only read the layer cache that `image.yml` writes;
  the full image's cache keeps only its own layers (`mode=min`).
- Remove every mention of the old project
- Website: back to Libertinus; drop the colophon, the licence and the tex-thesis note
- Test: match the SPARQL host exactly, not as a substring of the URL
- References: ask dblp's SPARQL service when its search API is walled
- Website: set it like the papers it checks
- Reference sources: Europe PMC first-byte time, keyless 429 note, mature pnpm pins
- Venue and Action: linear acknowledgments heading; private temp folder for the Action report
- Test: compare the skills symlink target with / on every platform
- Test: use the shared tempDir helper in the venue deadline test
- Test: one case per image.yml path filter in the automerge test
- Document the browser check's profiles, DOIs and limits; changelog
- Rebuild action/dist for the venue and anonymity changes
- Raise the coverage floors to just under the measured numbers
- MCP stdio test: no Docker in the server subprocess
- Read the PDF for anonymity-acknowledgments
- Privacy doc test: read the browser sources list from pipeline.ts
- Add a deadline field to venue profiles
- Site: run the browser check through a DOM-free pipeline, with a parity test
- Stop ci and image.yml overwriting each other's layer cache
- Pin Debian packages and fonts in the images; jlink the check image's Java
- Remove dead exports, check eval rule ids, sharpen snapshot tests
- VS Code task: build the ${workspaceFolder} variable without an escape
- Run the live lookup tests weekly and document them
- Share report rendering between check and the Action; test the Action
- Document packaging, the MCP Registry step and usage counts
- Record public usage counts monthly, without telemetry
- Serve Homebrew, Scoop, Nix and the MCP Registry from this repository
- Test uncovered CLI and core paths
- MCP: typed input schemas instead of casts in the argument validator
- Test reference-duplicate, reference-uncited and verapdf-error
- check --watch tests: wait on output, not fixed sleeps
- Tests: drop unused helper copies, share the live ones, clean up temp dirs
- Add check --gcc and init --here --vscode for editor diagnostics
- MCP stdio test: wait on stdout events, not a polling budget
- Test CLI code against the core sources, not core/dist
- Guard: read a .bib file through one open handle
- Docs and changelog for the template, skill and guard changes
- Paper template: one \author that anonymous mode changes
- Site: drop tags from table labels with a plain scan, not a regex
- Agent instructions: venue kit, make fallback, arXiv facts, fewer contradictions
- Site: table labels carry no angle brackets at all
- Slides template: basic accessibility checks and a bibliography
- Thesis template: front matter, declaration, AI-use stub, self-lettering appendices
- Docs: the browser check resolves arXiv DOIs through doi.org (DataCite)
- Rebuild the Action for the arXiv DOI lookup
- Note the browser check and site fixes in the changelog
- Test the site fixes: DataCite lookups, profiles, limits, focus, tables
- Site: keyboard-scrollable tables, hero fixes, theme toggle, descriptions
- Browser check: allow DataCite hosts, venue profiles, file limits
- Look up arXiv ids by their DataCite DOI when arXiv may not be asked
- Paper template: anonymous mode, camera-ready, limitations, theorems, algorithms
- Test: escape backslashes too when building a Markdown table cell
- Rebuild the Action for the new cite line in overfull --help
- Templates: keep figure PDFs, slim image, make targets for agents, preflight workflow
- Docs: compare with Overleaf's Citation Reviewer; PDF and log for Overleaf
- Repository hygiene: Node 22, one TeX Live pin, .gitattributes, stale names
- Corpus: real TeX Live logs for bibliography-stale; no case for font-feature-missing
- Bibliography attribution: stop an unclosed label or key at the next entry
- Guard: allow removing whole .bib entries, act only in Overfull projects
- Tests never use the machine's Docker; add OVERFULL_NO_DOCKER
- Docs: one list of data sent online; test the CLI reference against --help
- Log analysis: one way to match whitespace after \bibitem; explicit rerun anchors
- Release notes: minor bump for additions, one heading each, dated
- Note the log, venue and arXiv fixes in the changelog; rebuild the Action
- Test: read the revision file directly instead of running cat
- Add corpus cases for the seven log rules that had none
- Dependabot: semver-major-days only where it is supported (npm)
- Compile pdf.js in the standalone bundle only when a PDF is read
- Docs: watchdog sweep, release order, tag ruleset
- CI: verdict for every main commit, fewer runners, self-restart
- Release: build and tag images before the tag; publish edge after ci
- Automerge: update branches behind main, start only what applies
- Watchdog: hourly sweep for runs started with GITHUB_TOKEN
- Rewrite the arXiv bibliography rules for arXiv's current build
- Rebuild action/dist for the CLI changes
- Document the CLI changes and the skipped report status
- Add an MCP build tool behind --allow-build; word MCP errors for clients
- Ask in init only when a person can answer; add --yes; catch template typos
- Make overfull diff work in a fresh project; one exit code for an incomplete PDF
- Find overfull.yml above the current folder; validate pages and doctor input
- Regenerate pnpm lockfile during pin updates
- Sync pnpm lockfile version
- Initial plan
- Update pinned tools
- Use one problem order and one code-span rule in every report format
- Attribute .bbl errors in linear time and only inside the bibliography
- Fix bibliography tool, rerun folding and spanning boxes in log analysis
- Find the innermost open file in constant time in the log parser
- Skip the author check for venue classes that hide the authors
- Keep reference answers between check --watch runs
- Let CLI tests turn off the reference request spacing
- Docs: slim image first, and how to run the images as yourself
- CI: smoke-test the images as a non-root user
- Default the Docker image to 3-slim
- Install missing TeX packages with --engine docker, and survive tlmgr updates
- Turn .dockerignore into an allow-list
- Complete the slim image and let any user install packages in it
- Install veraPDF without its GUI
- Reuse the check image's heavy layer across releases
- Make LaTeX start fast for non-root users in the TeX images
- Strip CDATA in one linear pass (arXiv answers, veraPDF reports)
- Tests: Windows paths in tool-paths, parsed hostnames in fetch fakes
- veraPDF reports: decode out-of-range numeric entities without throwing
- Docs: references in any script, DOI fallbacks, CrossRef spacing, mailto
- init: offer references.mailto from git user.email, with consent
- Make reference checking correct and resilient
- Describe the new protections in SECURITY.md
- Verify build provenance in the installers when gh is logged in
- Delay new dependency versions and gate the release job
- Run tools by absolute path, never by bare name
- Refuse symlinked report files in check --write and the Action
- Never take over a fork PR in automation-pr.sh
- Sanitize publisher BibTeX with an allowlist of TeX commands
- Ignore references.cache: project in the project's own config
- Dependency updates: npm group, sigstore/cosign-installer.

### Fixed

- Reference check: dblp answers again. Its search API now sends every automated request to a bot wall (HTTP 202, issue #114); the title search then asks dblp's SPARQL service (`sparql.dblp.org`) instead, and remembers the wall for the rest of the run
- Reference check: Europe PMC gets the whole 10 s timeout to start answering, not 4 s; it runs the search before it sends headers, and healthy answers took up to 9 s
- Maintenance: the weekly reference-source check no longer reports Semantic Scholar as broken when its keyless budget runs out on the second query (it is a note, as on the first)
- Maintenance: the pin updater takes only pnpm releases at least as old as `minimumReleaseAge` (7 days); it had pinned pnpm 12.21.0 four days after release, and pnpm then refused to install itself locally until it was 7 days old
- Browser check: a "??" in the PDF that the build log already reports (an undefined reference or citation) is no longer counted twice, as in `overfull check`.
- Docs: the privacy notes in the FAQ, SECURITY.md and the guide listed only some
  of the services that receive data. One list in
  [References](docs/guide/references.md#what-leaves-your-machine) now says which
  service receives what (DOI; title, first author and year; arXiv, PubMed and ACL
  ids), for the command line and the browser check, and a test keeps it in step
  with the code.
- Docs: the CLI reference missed `guard`, `check --project-cache`, the ACL, PMID and
  PMCID ids of `cite`, `guard --hook codex` and venue ids for `--profile`, and said
  every command takes `--json` (`mcp` does not). A test now compares the reference,
  the README and `overfull --help` with each command's `--help`.
- README: the Claude Code plugin install command (`/plugin marketplace add
  amet13/overfull`, then `/plugin install overfull@overfull`); the repository is not
  a GitHub template.
- Releases: the images are tagged before the GitHub release and `v3` are created, so a release can no longer come out without its images
- References: titles in Cyrillic, Chinese, Arabic and other non-Latin scripts
  were always reported as not found; a title without letters or digits is now
  "could not be checked", never "not found".
- References: DOIs and eprints with TeX escapes (`\_`) were reported as
  non-existent.
- References: when doi.org failed, a wrong DOI could come out verified through
  the title search.
- References: an out-of-range numeric entity in an index answer, or any other
  unexpected exception in one entry, stopped the whole check; it now affects
  only that entry.
- References: an index answer of an unexpected shape is reported as "returned
  unexpected data" instead of a JavaScript TypeError.
- References: the arXiv batch now also covers ids whose cached answer is empty
  or too old.
- Docker images: LaTeX starts as fast for a non-root user as for root (it took about a minute in the full image)
- Slim image: on-demand installs work for any user, survive a critical tlmgr update, and fall back to the frozen repository after the yearly TeX Live release
- `overfull check --watch` keeps each reference's last answer when only the log, PDF or `.aux` changed; before, re-runs went offline and verified entries became "not checked" errors.
- `overfull init --here` exited 0 with nothing written when stdout was a terminal but stdin was not.
- `overfull init papr` created a thesis in `papr/`; a near miss of a template name now says "Did you mean `paper`?", and extra arguments are refused.
- `overfull pages` reported success for a broken render (a 1×1 PNG); each image is now checked against the page size.
- `overfull build` suggested a made-up `thesis.tex` when the main file was missing; it now names the real cause.
- `overfull diff --engine` accepted any value.
- An invalid `overfull.yml` showed a YAML error cut off after "column 5:"; the whole message, with the line it points at, is shown.
- `overfull check --watch` also watches a build folder whose name starts with a dot, no longer adds an abort listener on every tick, and names `--html` in its refusal.
- Documented `status: "skipped"` (nothing checked, exit 1) in the JSON report schema and exit codes.
- Venue: `anonymity-author-named` no longer fails a submission whose venue class hides the
  authors in review mode, and it expands `\author{\PaperAuthors}` macros from the sources.
- Log: a missing `.bbl` in a natbib or BibTeX project says BibTeX (not Biber) and uses the
  real job name.
- Log: undefined references are folded into "rerun LaTeX" only when labels changed, not for
  rerunfilecheck or longtable reruns.
- Log: parsing a log with many unmatched `(` is linear again (a 1 MB log took 26 s).
- Log: `.bbl` error attribution is linear, and only moves errors at or after the
  bibliography.
- Log: overfull boxes "at lines 13--1" are dropped when an error sits in their paragraph;
  "overfull boxs" is "overfull boxes".
- Log: an error raised inside a TeX Live package while it loads points at the project file
  that loaded it, not at the package's line.
- Browser check: DataCite DOIs (Zenodo, figshare, arXiv, software) failed as a
  network error, because the page's Content-Security-Policy blocked the host
  doi.org redirects to. It now allows data.crosscite.org and api.datacite.org,
  and no longer lists export.arxiv.org and dblp.org, which the page never calls.
- Browser check: an entry that has an arXiv id or DOI but could not be checked
  says to run `overfull check`, not to "add the DOI".
- Browser check: an empty file is named ("the file is empty") instead of a
  report of 0 checks.
- Site: wide tables in the guide scroll with the keyboard (a focusable region
  around each table), and the hero terminal sample wraps instead of being cut off.
- Templates' `.gitignore` ignored PDF figures (`*.pdf`); it now ignores only PDFs in the project folder, and `notes/reviews.md`.
- `sync-templates` deletes the template copies of files removed from `shared/agents/`.
- `anonymity-acknowledgments` reads the PDF when there is one, so the paper
  template's anonymous mode (which leaves the acknowledgments out with an `\if`
  switch) no longer warns; without a PDF the sources are searched as before.
- Docs: the browser check's venue profiles, `profile:` from `overfull.yml`,
  DataCite DOIs and what only `overfull check` does; DOIs from other registration
  agencies (mEDRA, JaLC, KISTI) are blocked by the site's security policy.

### Security

- `overfull cite` keeps only an allowlist of TeX commands (accents, formatting, text and math symbols) in publisher BibTeX; every other command is printed, not run, so a crafted DOI record cannot embed local files in the PDF
- Automation: a pull request from a fork whose branch is named `automation/...` is no longer retitled and labelled as the automation PR
- `check --write` and the Action's `sarif` input refuse a report file that is a symlink or leaves the project through one; relative `--write` paths must stay inside the project
- Tools (`docker`, `pdffonts`, `verapdf`, `latexmk`, `git`…) run from their absolute path on PATH, never by bare name, so on Windows a file in the project named like the tool cannot run; relative PATH entries are skipped
- Supply chain: Dependabot waits 7 days before proposing a new version (30 for an npm major), pnpm installs nothing published less than 7 days ago, and the release job runs in a `release` environment that can require the maintainer's approval
- The installers also run `gh attestation verify` on the download when the GitHub CLI is installed and logged in (skipped without it)
- A project's own `overfull.yml` can no longer turn on its in-repository reference cache (`references.cache: project` is ignored with a notice), so a planted cache cannot mark made-up references as verified
- Action: outside GitHub Actions (no `RUNNER_TEMP`), the JSON report goes to a new private folder, never a fixed path in the shared temp folder that another user could create first
- Venue check: the acknowledgments-heading pattern no longer slows to seconds on PDF text with a heading word followed by a long run of tabs or spaces

## [v3.1.2] - 2026-11-16

Changes merged since v3.1.1, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

Faster everywhere: a slim image, parallel CI, releases that retag instead of
rebuilding, and a quicker CLI.

### Added

- `ghcr.io/amet13/overfull:3-slim`: TeX Live's basic scheme plus LuaLaTeX, the
  recommended LaTeX packages and fonts, and what the templates use, about a fifth
  of the full image. `overfull build` installs any other package from CTAN on
  demand, including a missing biblatex style, and builds again
  (`OVERFULL_TEX_INSTALL=1`). The template workflows use
  it. It replaces the medium image; the `-medium` tags now point to it.
- `overfull check --write format=file` (repeatable) writes json, markdown,
  annotations, sarif or html from one run; `overfull check --html` prints a
  self-contained, printable HTML report. The browser check can download the same
  page.
- The home page shows what `overfull check` prints for a draft, from the CLI's own
  formatter.

### Changed

- The CLI starts in about half the time: commands load only when used and Node's
  compile cache is on.
- The arXiv ids of a bibliography are fetched in one request instead of one
  every three seconds.
- Images: the CLI is one bundled file added last, built without TeX Live, so a
  code change never rebuilds a TeX layer; the check image no longer builds on
  TeX Live.
- CI builds the full, slim and check images in parallel and the templates once;
  a release retags the images already built on `main`.
- The template workflows build with `overfull build` and run `overfull check`
  once (annotations, job summary and an HTML report).
- The scheduled upkeep is one `maintenance.yml` workflow.
- Automation PRs merge themselves when CI passes
- CI: no duplicate runs on automation PRs; re-run jobs that never got a runner
- CI: catch failures before main; stop timing tests failing on slow runners
- Slim image and on-demand installs: retry when a CTAN mirror fails
- Docs: on-demand installs cover missing biblatex styles
- Install biblatex-ieee in the slim image; install missing biblatex styles on demand
- Test: check for script and img tags in any letter case (CodeQL js/bad-tag-filter)
- Docker: install libatomic1 where Node.js runs in the builder
- Website: real CLI output on the home page, tool-first check page, report download; docs
- Docker and CI: slim image, CLI layer apart from TeX, parallel image jobs, release by retag
- CLI: faster start, one check with many report files, HTML report, batched arXiv, TeX packages on demand
- Dependency updates: npm group (#96).

### Fixed

- The pin updater updated only the first copy of a pinned version, so the check
  image kept an old veraPDF.

## [v3.1.1] - 2026-11-11

Changes merged since v3.1.0, each after the full test suite and the template
builds passed. Released automatically by autorelease.yml.

### Added

- Venue profiles: ECCV 2026 and AISTATS 2027.
- Releases ship a gzip copy of each executable (about 50 MB instead of 150 MB);
  the installers use it and check both files.
- Automation: a weekly health check of every reference source, a monthly refresh
  of the recorded answers the tests replay, style-file hashes that follow each
  venue's official kit (new `kit` field), and venue-page change diffs in the
  monthly venue issue (`node scripts/venues-watch.mjs --accept <id>`).

### Changed

- **References: "not found" no longer needs dblp.** An invented title is reported
  as not found when CrossRef and one more general index (OpenAlex, Semantic
  Scholar or dblp) answered and none knows it. dblp now answers automated
  requests with a bot check, so in 3.1 nearly every invented title ended as
  "could not be checked". A title that other works share is "could not tell",
  never "not found". On the recorded responses, 17 of 17 fabricated entries are
  detected (was 13) and no real one is called not found. The browser check also
  asks OpenAlex.
- **Nothing checked is not a pass.** When every check is skipped (no log, PDF or
  `.bib` found), the status is `skipped` ("NOTHING CHECKED"), the report says
  why, and `overfull check` and the Action fail unless `--fail-on never`. With
  no main file and no PDF, the venue check is skipped too.
- A cited key with no `.bib` entry is reported once (`citation-key-missing`), not
  also as `undefined-citation`.
- Offline, problems found without the network decide the references status and
  lead its summary. Counts are pluralised; page limits read "The main text is 10
  pages; the limit is 9".
- `overfull cite` writes the published version when the arXiv record names its
  DOI, keeping the arXiv id; it never writes the non-standard `collection` field.
- `overfull --help` lists `init --here` (`adopt` stays an alias).
- Many lookup failures caused by a bot wall fold into one warning.
- Fix the slow trailing-punctuation regex in parseDoi (CodeQL js/polynomial-redos)
- Cleanup: remove the plan, unexport 32 more declarations, share the identifier checks
- Automation runs without API keys or repository secrets
- Format log/paths.ts
- Drop npm publishing: Overfull ships only through GitHub
- Revert "npm: publish the single-file CLI as `overfull` when an NPM_TOKEN secret exists"
- Rebuild the bundled Action
- Changelog for the next release; plan status
- npm: publish the single-file CLI as `overfull` when an NPM_TOKEN secret exists
- Venue profiles: ECCV 2026 and AISTATS 2027, from the official pages and kits
- Remove an unused log helper; format
- Export only what other modules use (55 declarations were exported for nothing)
- Skills: trim add-citation, fix outdated sources and rules
- Keep outside data current: source health, recording refresh, venue kits and page changes
- Rewrite ARCHITECTURE.md from the code as it is; --profile help names venue ids
- Smaller downloads, one name per command, declared dependencies
- CI survives mirror outages; tests for bibliography attribution, Semantic Scholar, MCP framing
- cite: write the published version when arXiv names one; never write collection
- Reports: nothing checked is not a pass; one finding per missing key; clearer summaries
- References: call an invented title not found when CrossRef and one more index agree
- Plan: keep outside data current (source health, recordings, venue kits and pages)
- Add an improvement plan from a fresh audit of 3.1.0
- Fix the open CodeQL findings

### Fixed

- CI no longer depends on Ubuntu's package mirrors for the website tests, and
  every install step has a time limit.
- Tests for the bibliography error attribution, the Semantic Scholar source and
  the MCP framing; coverage floors are enforced in CI.
- Cleanup: 87 declarations that only their own file used are no longer
  exported, two dead functions and the improvement plan are removed, and the
  DOI and arXiv checks share their assessment and failure handling.

## [v3.1.0] - 2026-11-10

**Any project first.** Overfull now starts from the paper you already have: one command checks any
LaTeX project, and templates become one way in among several.

### Added

- `overfull init --here` (alias `overfull adopt`) adds Overfull to an existing
  project: it detects the main file, engine, bibliography and backend, and the
  venue style file, and writes a commented `overfull.yml`. `--agents`, `--ci`,
  `--make`, `--hooks` (or `--all`) add agent files, a workflow, a Makefile and
  a git pre-commit hook. It never touches `.tex` or `.bib` files.
- `overfull guard`: `--staged` refuses commits that add bibliography entries
  that neither came from `overfull cite`, carry an author note, nor verify;
  `--hook` blocks direct `.bib` edits by Claude Code, Codex CLI and Gemini CLI.
  `.pre-commit-hooks.yaml` for the pre-commit framework.
- `overfull mcp`: a dependency-free Model Context Protocol server (stdio) with
  `check`, `cite`, `explain`, `pages` and `doctor`.
- Claude Code plugin and marketplace manifests: skills, the guard hook and the
  MCP server in one install. Gemini CLI extension (`gemini-extension.json`):
  skills and the MCP server.
- Venue profiles as data (`venues/*.yml`, each with its sources and check
  date): NeurIPS 2026, ICLR 2027, ICML 2026, CVPR 2027, AAAI-27, ACL Rolling
  Review, EMNLP 2026, Springer LNCS, IEEE conferences (IEEEtran) and ACM
  conferences (acmart sigconf). New rules `style-file-modified`,
  `layout-tampering`, `anonymity-link`, `venue-profile-stale`, and
  `text-outside-block` (text in the margin, measured on the PDF against the
  style file's text block).
- Reference sources: Semantic Scholar, ACL Anthology (ids and URLs), Europe
  PMC (PMID, PMCID), keyless OpenAlex when DBLP cannot be reached. New rules
  `reference-retracted`, `reference-published-version`, `reference-duplicate`,
  and `reference-uncited` (off by default, `references.reportUncited`).
- `overfull check` takes files as arguments, finds the main file without
  `overfull.yml`, says what it assumed, shows progress on a terminal, and has
  `--main`, `--refresh` and `--sarif`.
- Action: `sarif` input and output.
- `ghcr.io/amet13/overfull:<version>-check`: the CLI, veraPDF and poppler
  without TeX Live. `ghcr.io/amet13/overfull:<version>-medium`: TeX Live's
  medium scheme plus the collections the templates need; CI builds the
  templates in it.
- `overfull check --watch` checks again whenever the log, PDF, `.aux` or a
  `.bib` file changes.
- A native build for Intel Macs (`overfull-darwin-x64`). Each release
  attaches a Homebrew formula and a Scoop manifest generated from its
  checksums (`packaging/`).
- References: an entry that links to its OpenReview page and that no index
  has yet is "could not be checked", not "not found".
- Guide pages: How it compares (other reference checkers, from their own
  pages), How accurate is the reference check, Does it help agents; the last
  two render measured results once they are committed.
- A test checks that every `overfull` command quoted in the docs exists and
  uses real flags.
- `install.sh` and `install.ps1`, served from the website; they verify the
  download against `SHA256SUMS` and need no administrator rights.
- The browser check accepts a project `.zip` (such as Overleaf's source
  download) or a folder.
- `bench/refs/`: a reference-check benchmark (124 real, 90 fabricated
  entries), run monthly. `evals/`: 13 agent tasks with three variants. No
  measured results are published yet.

### Changed

- A reference source that times out or fails twice is skipped for the rest of
  the run; sources for one entry are asked at the same time. Cached records
  last 30 days, "not found" 1 day.
- Reference messages: wrong-work identifiers are counted separately; "could
  not be checked" is one sentence with one line per source.
- `page-limit-label-missing` is reported only when pages were counted.
- `overfull doctor` reports the CrossRef API as reachable instead of showing
  an HTTP status.
- `AGENTS.md` no longer assumes the template layout, and is shorter (1,477 to
  842 words) with every rule kept.
- Guide: existing project, CI and Overleaf come first; new pages on existing
  projects, MCP, accuracy and evals.

## [v3.0.0] - 2026-11-10

**Overfull**, a preflight kit for LaTeX papers and theses that works with AI
coding agents and by hand.

### Added

- `overfull` CLI: `init`, `build`, `check`, `cite`, `pages`, `diff`,
  `explain`, `doctor`, all with `--json` for agents.
- Five checks in `@overfull/core` (browser-safe):
  - **build**: TeX errors grouped by root cause with plain-language fixes,
    proven by a 49-case corpus recompiled on TeX Live 2026.
  - **output**: `??`, `[?]`, stale bibliography, overfull boxes, floats past
    the main text.
  - **references**: verification against CrossRef, doi.org, DBLP, arXiv and
    OpenAlex. Outcomes are verified, mismatch, not found, unverifiable or
    lookup failed, never "fake".
  - **accessibility**: tagging, alt text (also from the source, for
    `\includegraphics` and `tikzpicture`), language, title, fonts, veraPDF
    PDF/UA.
  - **venue**: page limits, paper size, double-blind anonymity, AI-use
    disclosure (including placeholders), arXiv rules.
- `overfull cite` adds only real references; ambiguous titles list candidates
  instead of guessing; entries carry a tamper-evident `x-overfull` marker, and
  `references.requireCite` makes unproven references errors.
- GitHub Action (`uses: amet13/overfull@v3`) with annotations, job summary,
  outputs and workflow-command injection protection.
- Templates `thesis`, `paper` and `slides`: thesis and paper are tagged
  PDF/UA-2 and pass veraPDF; every template builds with zero warnings and
  ships `AGENTS.md`, ten Agent Skills, pointers for Claude Code, Codex,
  Cursor, Copilot and Gemini CLI, a Dev Container and a CI workflow.
- Docker image `ghcr.io/amet13/overfull:3` for linux/amd64 and linux/arm64
  (TeX Live 2026, poppler, veraPDF, latexdiff, Node 26, the CLI), with build
  provenance.
- Standalone CLI on every GitHub release: `overfull.cjs` (Node 26+) and native
  executables for Linux (x64, arm64), macOS (arm64) and Windows (x64), with
  checksums and provenance. Overfull is not published to npm.
- Website with docs, a rule reference built from the corpus, and a
  browser-only check.
- Evals harness that scores agents with and without the kit.

### Changed

- Licenses: code is MIT; templates, skills and agent instructions are MIT-0
  (previously GPL-3.0 and CC BY-SA 4.0).
- The thesis template moved to `templates/thesis` and was rebuilt for PDF
  tagging (kernel sectioning, table headers, MathML), with consistent sample
  data.

### Removed

- The old single-template build, root `.vscode` settings and the deleted
  `.devcontainer` references.
