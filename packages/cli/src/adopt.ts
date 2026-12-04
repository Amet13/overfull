import {
  closeSync,
  cpSync,
  existsSync,
  fstatSync,
  lstatSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { dirname, join } from 'node:path';
import { profilesForStyleFile, resolveProfile } from '@overfull/core';
import { DEFAULT_IMAGE, latexmkrcDirs } from './config.js';
import { VSCODE_TASKS } from './gcc.js';
import { HOOK_SETTINGS_FILES, mergeHookSettings } from './guard/settings.js';
import { UsageError } from './io.js';
import { ambiguousMainError, detectMain, listFiles, MAX_TEX_BYTES } from './project.js';
import { insideRootForWrite, safeJobname, safeRelPath } from './safety.js';
import { agentKit } from './templates.js';

export type TexEngine = 'pdflatex' | 'lualatex' | 'xelatex';
export type BibBackend = 'biber' | 'bibtex' | 'none';

/** What `overfull init --here` found, each with a note on how it was found. */
export interface Detected {
  main: string;
  mainHow: string;
  jobname: string;
  jobnameHow: string;
  engine: TexEngine;
  engineHow: string;
  /** True when .latexmkrc names the engine (latexmk then needs no engine flag). */
  engineFromLatexmkrc: boolean;
  bib: string[];
  bibHow: string;
  backend: BibBackend;
  backendHow: string;
  documentClass: string | null;
  profile: string;
  profileHow: string;
  /** Style and class files that were looked up in the venue data. */
  styleFiles: string[];
  /** The profile counts pages up to this label, and no source has it yet. */
  endLabel?: string;
}

/** Maps a latexmk/TeX engine word to an engine; undefined for anything else (`latex`, `tex`). */
function engineWord(word: string): TexEngine | undefined {
  const w = word.toLowerCase();
  if (w === 'pdflatex' || w === 'pdftex') return 'pdflatex';
  if (w === 'lualatex' || w === 'luatex') return 'lualatex';
  if (w === 'xelatex' || w === 'xetex') return 'xelatex';
  return undefined;
}

/** Engine named in a `.latexmkrc` / `latexmkrc`, with the line that named it. */
function engineFromLatexmkrc(root: string): { engine: TexEngine; how: string } | undefined {
  for (const name of ['.latexmkrc', 'latexmkrc']) {
    const p = join(root, name);
    if (!existsSync(p)) continue;
    const text = readFileSync(p, 'utf8').replace(/(^|[^\\$])#.*$/gm, '$1');
    const mode = /\$pdf_mode\s*=\s*(\d)/.exec(text)?.[1];
    const prog = /\$pdflatex\s*=\s*['"]([^'"]*)['"]/.exec(text)?.[1] ?? '';
    const named = /lualatex/.test(prog) ? 'lualatex' : /xelatex/.test(prog) ? 'xelatex' : undefined;
    if (mode === '4') return { engine: 'lualatex', how: `\`$pdf_mode = 4\` in ${name}` };
    if (mode === '5') return { engine: 'xelatex', how: `\`$pdf_mode = 5\` in ${name}` };
    if (named) return { engine: named, how: `\`$pdflatex\` runs ${named} in ${name}` };
    if (mode === '1') return { engine: 'pdflatex', how: `\`$pdf_mode = 1\` in ${name}` };
    return undefined;
  }
  return undefined;
}

type Source = { path: string; raw: string; text: string };

/** All project .tex files, comments removed, with their paths. */
function readSources(root: string): Source[] {
  const out: Source[] = [];
  for (const path of listFiles(root)) {
    if (!/\.tex$/i.test(path)) continue;
    // Size check and read go through one descriptor, so the file cannot be
    // swapped in between.
    let fd: number | undefined;
    try {
      fd = openSync(join(root, path), 'r');
      if (fstatSync(fd).size > MAX_TEX_BYTES) continue;
      const raw = readFileSync(fd, 'utf8');
      out.push({ path, raw, text: raw.replace(/(^|[^\\])%.*$/gm, '$1') });
    } catch {
      /* unreadable: ignored */
    } finally {
      if (fd !== undefined) closeSync(fd);
    }
    if (out.length >= 400) break;
  }
  return out;
}

const THESIS_CLASSES = new Set(['report', 'book', 'memoir', 'scrreprt', 'scrbook']);

export interface DetectOptions {
  /** `--main`: use this file instead of detecting one. */
  main?: string;
  /** Venue lookup for a style file name; tests inject one. Default: the built-in venue data. */
  styleLookup?: (fileName: string) => string[];
}

/** The main file and how it was found: `--main`, or the one detection is sure of. */
function findMainFile(root: string, rc: ReturnType<typeof latexmkrcDirs>, given?: string) {
  if (given !== undefined) {
    const main = safeRelPath(given);
    if (!existsSync(join(root, main))) throw new UsageError(`Main file not found: ${given}`);
    return { main, mainHow: 'given with --main' };
  }
  const found = detectMain(root, [
    ...new Set(['.', rc.outDir ?? '.', rc.auxDir ?? rc.outDir ?? '.']),
  ]);
  if (found.main) {
    const mainHow =
      found.how === 'main.tex'
        ? 'the file is named main.tex'
        : found.how === 'matching build output'
          ? 'the only .tex file with \\documentclass that has a matching .log or .pdf'
          : 'the only .tex file here with \\documentclass';
    return { main: found.main, mainHow };
  }
  if (found.candidates.length > 1) throw ambiguousMainError(found.candidates);
  throw new UsageError(
    'No .tex file with \\documentclass found in this folder. Run this in the folder of your LaTeX project, or name the file with `--main path/to/main.tex`.',
  );
}

/** The engine: .latexmkrc, then a `% !TEX program` line, then what the packages need. */
function detectEngine(
  root: string,
  mainRaw: string,
  all: string,
): Pick<Detected, 'engine' | 'engineHow' | 'engineFromLatexmkrc'> {
  const viaRc = engineFromLatexmkrc(root);
  if (viaRc) return { engine: viaRc.engine, engineHow: viaRc.how, engineFromLatexmkrc: true };
  const magic = /^\s*%\s*!T[eE]X\s+(?:TS-)?program\s*=\s*([A-Za-z]+)/m.exec(mainRaw)?.[1];
  const magicEngine = magic ? engineWord(magic) : undefined;
  const pick = (engine: TexEngine, engineHow: string) => ({
    engine,
    engineHow,
    engineFromLatexmkrc: false,
  });
  if (magicEngine) return pick(magicEngine, `\`% !TEX program = ${magic}\` line`);
  if (
    /\\(?:usepackage|RequirePackage)(?:\[[^\]]*\])?\{[^}]*\b(?:fontspec|unicode-math)\b/.test(all)
  ) {
    // fontspec and unicode-math run only on LuaLaTeX or XeLaTeX.
    const xe = /\\XeTeX|\\usepackage(?:\[[^\]]*\])?\{[^}]*\b(?:xeCJK|xltxtra|xunicode)\b/.test(all);
    return xe
      ? pick('xelatex', 'fontspec or unicode-math is loaded together with XeTeX-only commands')
      : pick('lualatex', 'fontspec or unicode-math is loaded, which needs LuaLaTeX or XeLaTeX');
  }
  if (/\\DocumentMetadata\b/.test(all) && /\\directlua|luacode|luatex|lualatex/i.test(all))
    return pick('lualatex', '\\DocumentMetadata is used together with LuaTeX commands');
  return pick('pdflatex', 'no engine setting found: pdfLaTeX is the LaTeX default');
}

/** The .bib files the sources name (relative to the main file), else every .bib in `root`. */
function detectBib(
  root: string,
  main: string,
  sources: Source[],
): Pick<Detected, 'bib' | 'bibHow'> {
  const mainDir = dirname(main);
  const bib: string[] = [];
  const bibWhere = new Set<string>();
  const add = (f: string, how: string) => {
    if (/^[a-z]+:\/\//i.test(f) || f.startsWith('/') || f.split(/[\\/]/).includes('..')) return;
    const p = mainDir === '.' ? f : join(mainDir, f).split('\\').join('/');
    if (!bib.includes(p)) bib.push(p);
    bibWhere.add(how);
  };
  for (const s of sources) {
    for (const m of s.text.matchAll(/\\addbibresource(?:\[[^\]]*\])?\{([^}]+)\}/g))
      add((m[1] as string).trim(), `\\addbibresource in ${s.path}`);
    for (const m of s.text.matchAll(/\\bibliography\{([^}]+)\}/g)) {
      for (const b of (m[1] as string).split(',')) {
        const name = b.trim();
        if (name) add(name.endsWith('.bib') ? name : `${name}.bib`, `\\bibliography in ${s.path}`);
      }
    }
  }
  if (bib.length) return { bib, bibHow: [...bibWhere].join(', ') };
  const rootBibs = readdirSync(root)
    .filter((f) => f.endsWith('.bib'))
    .sort();
  return {
    bib: rootBibs,
    bibHow: rootBibs.length
      ? 'no \\bibliography or \\addbibresource found; every .bib file in this folder'
      : 'no \\bibliography, \\addbibresource or .bib file found',
  };
}

function detectBackend(all: string, hasBib: boolean): Pick<Detected, 'backend' | 'backendHow'> {
  const biblatex = /\\(?:usepackage|RequirePackage)(?:\[([^\]]*)\])?\{[^}]*\bbiblatex\b/.exec(all);
  if (biblatex) {
    return /backend\s*=\s*bibtex/i.test(biblatex[1] ?? '')
      ? { backend: 'bibtex', backendHow: 'biblatex is loaded with backend=bibtex' }
      : { backend: 'biber', backendHow: 'biblatex is loaded without backend=bibtex' };
  }
  if (hasBib || /\\bibliographystyle\b/.test(all))
    return { backend: 'bibtex', backendHow: 'no biblatex; \\bibliography with BibTeX' };
  return { backend: 'none', backendHow: 'no bibliography found' };
}

/** The venue profile: from a venue style file, else thesis for a chaptered thesis class, else generic. */
function detectProfile(
  root: string,
  all: string,
  documentClass: string | null,
  lookup: (fileName: string) => string[],
): Pick<Detected, 'profile' | 'profileHow' | 'styleFiles'> {
  const names = new Set<string>();
  for (const f of listFiles(root)) if (/\.(sty|cls|bst)$/i.test(f)) names.add(f);
  for (const m of all.matchAll(/\\(?:usepackage|RequirePackage)(?:\[[^\]]*\])?\{([^}]+)\}/g))
    for (const p of (m[1] as string).split(',')) names.add(`${p.trim()}.sty`);
  if (documentClass) names.add(`${documentClass}.cls`);
  const styleFiles = [...names].sort();
  const profiles = new Set<string>();
  for (const n of styleFiles) for (const id of lookup(n)) profiles.add(id);
  const known = styleFiles.filter((n) => lookup(n).length > 0);
  const result = (profile: string, profileHow: string) => ({
    profile,
    profileHow,
    styleFiles: known,
  });
  if (profiles.size === 1) {
    const only = [...profiles][0] as string;
    return result(only, `the project uses a style file of the "${only}" venue`);
  }
  if (profiles.size > 1)
    return result(
      'generic',
      `style files match several venues (${[...profiles].sort().join(', ')}): choose one`,
    );
  const looksLikeThesis =
    documentClass &&
    ((THESIS_CLASSES.has(documentClass) && /\\chapter\b/.test(all)) ||
      /thesis|dissertation/i.test(documentClass));
  if (looksLikeThesis)
    return result(
      'thesis',
      `no known venue style file; class "${documentClass}" with chapters looks like a thesis`,
    );
  return result('generic', 'no known venue style file found, so no venue rules are assumed');
}

/** The class of `\documentclass` in the main file, or in any source when the main file has none. */
function documentClassOf(sources: Source[], main: string, all: string): string | null {
  const mainSrc = sources.find((s) => s.path === main);
  return (
    /\\documentclass(?:\[[^\]]*\])?\{([^}]+)\}/.exec(mainSrc?.text ?? all)?.[1]?.trim() ?? null
  );
}

/**
 * The venue profile `init --here` would write, and how it was found: from the venue's style
 * or class files, `thesis` for a report-like class with chapters, else `generic`. Used by
 * `check` when there is no overfull.yml.
 */
export function detectVenue(
  root: string,
  main: string,
  lookup: (fileName: string) => string[] = profilesForStyleFile,
): { profile: string; how: string } {
  const sources = readSources(root);
  const all = sources.map((s) => s.text).join('\n');
  const found = detectProfile(root, all, documentClassOf(sources, main, all), lookup);
  return { profile: found.profile, how: found.profileHow };
}

/** Reads the project in `root` and returns what overfull.yml will say. Never writes. */
export function detectProject(root: string, opts: DetectOptions = {}): Detected {
  const rc = latexmkrcDirs(root);
  const { main, mainHow } = findMainFile(root, rc, opts.main);
  const sources = readSources(root);
  const all = sources.map((s) => s.text).join('\n');
  const mainSrc = sources.find((s) => s.path === main);
  const jobname = safeJobname(rc.jobname ?? (main.split('/').pop() ?? main).replace(/\.tex$/i, ''));
  const jobnameHow = rc.jobname
    ? '`$jobname` in .latexmkrc'
    : 'the main file name, which is what latexmk uses';
  const documentClass = documentClassOf(sources, main, all);
  const bib = detectBib(root, main, sources);
  return {
    main,
    mainHow,
    jobname,
    jobnameHow,
    ...detectEngine(root, mainSrc?.raw ?? sources.map((s) => s.raw).join('\n'), all),
    ...bib,
    ...detectBackend(all, bib.bib.length > 0),
    documentClass,
    ...withEndLabel(
      detectProfile(root, all, documentClass, opts.styleLookup ?? profilesForStyleFile),
      all,
    ),
  };
}

/** Adds `endLabel` when the profile's page limit counts up to a label the sources lack. */
function withEndLabel<T extends { profile: string }>(
  found: T,
  all: string,
): T & Partial<Pick<Detected, 'endLabel'>> {
  let endLabel: string | undefined;
  try {
    endLabel = resolveProfile(found.profile).pageLimit?.endLabel;
  } catch {
    return found;
  }
  if (!endLabel || all.includes(`\\label{${endLabel}}`)) return found;
  return { ...found, endLabel };
}

const plain = (s: string) => (/^[A-Za-z0-9._/-]+$/.test(s) ? s : JSON.stringify(s));

const ENGINE_FLAG: Record<TexEngine, string> = {
  pdflatex: '-pdf',
  lualatex: '-lualatex',
  xelatex: '-xelatex',
};

/**
 * The image of the generated Makefile and workflow: the slim image. They build with
 * `overfull build`, which installs a missing TeX Live package on demand, so an existing
 * project that loads any package still builds.
 */
const BUILD_IMAGE = DEFAULT_IMAGE;

/** The text of overfull.yml: every value with a comment on how it was found. */
export function renderConfig(d: Detected): string {
  const bib = d.bib.length ? `[${d.bib.map(plain).join(', ')}]` : '[]';
  return `# overfull.yml: written by \`overfull init --here\` from what is in this folder.
# Each value has a comment saying how it was found. Change what is wrong.
# Docs: https://amet13.github.io/overfull/

# Main file: ${d.mainHow}.
main: ${plain(d.main)}
# Job name (the output is <jobname>.pdf and <jobname>.log): ${d.jobnameHow}.
jobname: ${d.jobname}
# Bibliography files: ${d.bibHow}.
bib: ${bib}
# Venue profile: ${d.profileHow}.
# Heuristic, kept simple: a venue style file found in the venue data picks that
# venue; a report, book or memoir class with \\chapter picks "thesis"; anything
# else is "generic". Run \`overfull explain --list\` and see the Venues page to change it.
profile: ${d.profile}
# Checks to run: all of them. Remove one to skip it.
checks: [build, output, references, accessibility, venue]
references:
  # Your e-mail lets CrossRef and OpenAlex put you in their faster "polite pool".
  # mailto: you@example.org
  ignore: []
  # Off here: the entries in your .bib file were not written by \`overfull cite\`,
  # so none carries its proof. Overfull still looks every entry up in the indexes.
  # Turn it on (true) once the bibliography grows only through \`overfull cite\`, or
  # when an AI agent works on this project: then an entry that no index verifies
  # and that \`cite\` did not write is reported as reference-unproven.
  requireCite: false
# No venue rules are set. For a page limit, add for example:
# venue:
#   pageLimit: { max: 8 }
build:
  engine: auto             # local latexmk if installed, otherwise Docker
  image: ${DEFAULT_IMAGE}  # the Overfull Docker image used when latexmk is not installed

# Found, and not settings (latexmk reads these from your project itself):
#   TeX engine: ${d.engine}, from ${d.engineHow}.
#   Bibliography backend: ${d.backend}, because ${d.backendHow}.
#   Document class: ${d.documentClass ?? 'not found'}, from \\documentclass in the main file.
`;
}

/** A `.latexmkrc` that selects the engine, written only when none exists and the engine is not LuaLaTeX. */
function renderLatexmkrc(d: Detected): string {
  return `# latexmk configuration written by \`overfull init --here\`.
# \`overfull build\` builds with LuaLaTeX when a project has no .latexmkrc; this file
# keeps ${d.engine}, which was found from: ${d.engineHow}.
$pdf_mode = ${d.engine === 'xelatex' ? 5 : 1};   # 1 = pdflatex, 4 = lualatex, 5 = xelatex
`;
}

/** The Makefile: modelled on the templates' Makefile, with the detected engine. */
export function renderMakefile(d: Detected): string {
  const T = '\t';
  return `# Makefile: shortcuts for building and checking the document.
# Written by \`overfull init --here\`. Uses the \`overfull\` CLI when it is installed;
# otherwise everything runs in the Overfull Docker image, so the only requirement is Docker.
#   make build                          build the PDF (${d.engine})
#   make build IMAGE=overfull:dev       use another image
#   make cite ARGS=10.1145/3442188.3445922   add a verified reference
# Run \`make help\` for all targets.

JOB    ?= $(shell sed -n 's/^jobname: *\\([^ #]*\\).*/\\1/p' overfull.yml)
IMAGE  ?= $(or $(OVERFULL_IMAGE),${BUILD_IMAGE})
BASE   ?= origin/main
PAGES  ?= 1-3
ARGS   ?=
RULE   ?=
# Engine flags are left out when .latexmkrc names the engine.
LATEXMK_FLAGS ?= ${[...(d.engineFromLatexmkrc ? [] : [ENGINE_FLAG[d.engine]]), '-interaction=nonstopmode', '-file-line-error'].join(' ')}
MAIN   ?= ${d.main}

OVERFULL := $(shell command -v overfull 2>/dev/null)
# Run as your own user so build files are not owned by root.
DOCKER   := docker run --rm -t -u "$(shell id -u):$(shell id -g)" -e HOME=/tmp \\
            -v "$(CURDIR):/work" -w /work $(IMAGE)

ifdef OVERFULL
  RUN_OVERFULL = overfull
else
  RUN_OVERFULL = $(DOCKER) overfull
endif

# latexmk directly, for the targets that need its options (watch, clean).
ifneq ($(shell command -v latexmk 2>/dev/null),)
  RUN_LATEXMK = latexmk
else
  RUN_LATEXMK = $(DOCKER) latexmk
endif

.DEFAULT_GOAL := help
.PHONY: help build watch check cite explain doctor pages diff clean

help: ## Show this help
${T}@awk 'BEGIN{FS=":.*## "} /^[a-z-]+:.*## /{printf "  make %-8s %s\\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## Build the PDF (overfull build; missing packages are installed in Docker)
${T}$(RUN_OVERFULL) build $(ARGS)

watch: ## Rebuild the PDF on every save
${T}$(RUN_LATEXMK) $(LATEXMK_FLAGS) -jobname=$(JOB) -pvc -view=none $(MAIN)

check: ## Preflight: build log, PDF, references, accessibility
${T}$(RUN_OVERFULL) check $(ARGS)

cite: ## Add a verified reference: make cite ARGS=<doi | arXiv:id | "title">
${T}$(RUN_OVERFULL) cite $(ARGS)

explain: ## Explain a check rule: make explain RULE=overfull-box
${T}$(RUN_OVERFULL) explain $(RULE)

doctor: ## Show what is installed and what can build
${T}$(RUN_OVERFULL) doctor

pages: ## Render pages to PNG for review, e.g. make pages PAGES=4-6
${T}$(RUN_OVERFULL) pages $(PAGES)

diff: ## PDF with changes against BASE (default origin/main)
${T}$(RUN_OVERFULL) diff --base $(BASE)

clean: ## Remove build files (keeps the PDF)
${T}$(RUN_LATEXMK) -c -jobname=$(JOB) $(MAIN)
`;
}

/** Lines to add to a Makefile that already exists. */
function makefileSnippet(d: Detected): string {
  const T = '\t';
  return `.PHONY: preflight
preflight: ## Overfull: build log, PDF, references, accessibility
${T}overfull check

# Build with the engine Overfull detected (${d.engine}); missing packages are installed:
#   overfull build
`;
}

/** The GitHub Actions workflow: modelled on templates/paper/.github/workflows/preflight.yml. */
export function renderWorkflow(d: Detected): string {
  return `# Build the PDF in the Overfull image, run the preflight and publish results.
# Written by \`overfull init --here\`. Engine: ${d.engine} (${d.engineHow}).
# Push: PDF artifact + job summary. Pull request: also a PDF of the changes.
# Uses the image ${BUILD_IMAGE}: the packages most papers need, and \`overfull build\`
# installs anything else it lacks.
name: preflight

on:
  push:
    branches: [main]
  pull_request:
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: \${{ github.workflow }}-\${{ github.ref }}
  cancel-in-progress: true

jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 20
    container:
      image: ${BUILD_IMAGE}
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          fetch-depth: 0 # full history for \`overfull diff\`
          persist-credentials: false

      # The job runs as root in the image while the checkout belongs to the
      # runner user: let git (used by \`overfull diff\`) trust this one directory.
      - name: Trust the checkout
        run: git config --global --add safe.directory "$GITHUB_WORKSPACE"

      - name: Build
        run: overfull build

      # One run: annotations on the changed lines, the report in the job summary and
      # as a shareable HTML page; its exit code sets the job status.
      - name: Preflight
        env:
          # Optional, for faster reference lookups that are rate-limited less: a contact
          # e-mail as a repository variable, an OpenAlex key as a secret. Unset is fine.
          OVERFULL_MAILTO: \${{ vars.OVERFULL_MAILTO }}
          OPENALEX_API_KEY: \${{ secrets.OPENALEX_API_KEY }}
        run: overfull check --annotations --write markdown="$GITHUB_STEP_SUMMARY" --write html=overfull-report.html

      # Also after a failed check: the PDF of the changes helps to review the fix.
      - name: Diff against base branch
        if: github.event_name == 'pull_request' && (success() || failure())
        env:
          BASE_REF: \${{ github.base_ref }}
        run: overfull diff --base "origin/$BASE_REF"

      - name: Upload PDF
        if: always()
        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        with:
          name: pdf
          path: |
            *.pdf
            *.log
            overfull-report.html
          if-no-files-found: warn
`;
}

export interface Parts {
  agents: boolean;
  ci: boolean;
  make: boolean;
  /** A git pre-commit hook (`--hooks`); installed by the caller, not part of the plan. */
  hooks?: boolean;
  /** `.vscode/tasks.json` with an `overfull check` task and its problem matcher (`--vscode`). */
  vscode?: boolean;
}

export interface PlannedFile {
  path: string;
  content: string | Buffer;
  /** Why the file is part of the run (printed with it). */
  note: string;
  /** A Makefile or .vscode/tasks.json is never overwritten, even with --force. */
  neverOverwrite?: boolean;
  /** Hook settings: when the file exists, the hook entry is merged in and other keys are kept. */
  mergeHooks?: boolean;
}

export interface Plan {
  files: PlannedFile[];
  /** `.claude/skills` -> `../.agents/skills`, when the agent kit is included. */
  link?: { path: string; target: string; copyFrom: string };
}

/** The files this run would write. Paths are relative to the project root. */
export function planAdopt(d: Detected, parts: Parts, root: string): Plan {
  const files: PlannedFile[] = [
    { path: 'overfull.yml', content: renderConfig(d), note: 'detected settings' },
  ];
  const hasRc = ['.latexmkrc', 'latexmkrc'].some((n) => existsSync(join(root, n)));
  if (!hasRc && d.engine !== 'lualatex') {
    files.push({
      path: '.latexmkrc',
      content: renderLatexmkrc(d),
      note: `keeps ${d.engine} (without a .latexmkrc, \`overfull build\` uses LuaLaTeX)`,
    });
  }
  let link: Plan['link'];
  if (parts.agents) {
    const kit = agentKit();
    if (!kit)
      throw new UsageError(
        'The agent files are not bundled with this overfull install (no template found). Reinstall overfull.',
      );
    for (const f of kit)
      files.push({
        path: f.path,
        content: f.content,
        note: 'agent files',
        ...(HOOK_SETTINGS_FILES.has(f.path) ? { mergeHooks: true } : {}),
      });
    link = { path: '.claude/skills', target: '../.agents/skills', copyFrom: '.agents/skills' };
  }
  if (parts.ci)
    files.push({
      path: '.github/workflows/preflight.yml',
      content: renderWorkflow(d),
      note: 'CI workflow',
    });
  if (parts.make)
    files.push({
      path: 'Makefile',
      content: renderMakefile(d),
      note: 'build and check targets',
      neverOverwrite: true,
    });
  if (parts.vscode)
    files.push({
      path: '.vscode/tasks.json',
      content: VSCODE_TASKS,
      note: 'VS Code task: problems in the editor',
      neverOverwrite: true,
    });
  return { files, ...(link ? { link } : {}) };
}

export interface Written {
  path: string;
  note: string;
}
export interface Skipped {
  path: string;
  reason: string;
}

export interface AdoptResult {
  written: Written[];
  skipped: Skipped[];
  /** Lines to add to an existing Makefile. */
  makefileLines?: string;
}

function lstatOrUndefined(p: string): ReturnType<typeof lstatSync> | undefined {
  try {
    return lstatSync(p);
  } catch {
    return undefined;
  }
}

type ApplyOpts = { force: boolean; dryRun: boolean };

/**
 * Handles a planned file whose path already exists. Records what happened in `result`
 * and returns true, or returns false when the file should be (over)written.
 */
function handleExisting(
  f: PlannedFile,
  p: string,
  st: NonNullable<ReturnType<typeof lstatOrUndefined>>,
  d: Detected,
  opts: ApplyOpts,
  result: AdoptResult,
): boolean {
  const skip = (reason: string) => {
    result.skipped.push({ path: f.path, reason });
    return true;
  };
  if (st.isSymbolicLink()) return skip('is a symbolic link; left alone');
  if (!st.isFile()) return skip('exists and is not a regular file');
  const content = typeof f.content === 'string' ? Buffer.from(f.content) : f.content;
  if (readFileSync(p).equals(content)) return skip('already there, unchanged');
  if (f.mergeHooks) {
    const merged = mergeHookSettings(readFileSync(p, 'utf8'), content.toString('utf8'));
    if (merged.error) return skip(merged.error);
    if (merged.text === undefined) return skip('already has the Overfull hook');
    if (!opts.dryRun) writeFileSync(p, merged.text);
    result.written.push({
      path: f.path,
      note: 'Overfull hook added; your other settings are kept',
    });
    return true;
  }
  if (f.neverOverwrite) {
    if (f.path === 'Makefile') result.makefileLines = makefileSnippet(d);
    return skip(
      f.path === '.vscode/tasks.json'
        ? 'exists; left untouched (add the task from the CLI guide by hand)'
        : 'exists; left untouched',
    );
  }
  return opts.force ? false : skip('exists; use --force to overwrite');
}

/** Creates the `.claude/skills` link (or a copy where links are not allowed) unless something is there. */
function applyLink(
  root: string,
  link: NonNullable<Plan['link']>,
  p: string,
  dryRun: boolean,
  result: AdoptResult,
): void {
  const st = lstatOrUndefined(p);
  if (st?.isSymbolicLink() && readlinkSync(p) === link.target) {
    result.skipped.push({ path: link.path, reason: 'already there, unchanged' });
    return;
  }
  if (st) {
    result.skipped.push({
      path: link.path,
      reason: st.isSymbolicLink()
        ? 'is a link to somewhere else; left alone'
        : 'exists; left alone',
    });
    return;
  }
  if (!dryRun) {
    mkdirSync(dirname(p), { recursive: true });
    try {
      symlinkSync(link.target, p, 'dir');
    } catch {
      // No symlink rights (Windows without developer mode): copy, as `overfull init` does.
      cpSync(join(root, link.copyFrom), p, { recursive: true });
    }
  }
  result.written.push({
    path: link.path,
    note: `link to ${link.target}, for Claude Code; a copy where links are not allowed`,
  });
}

/**
 * Applies a plan under `root`. Nothing is overwritten without `force`, no file
 * is removed, every path is checked to stay inside the project before the
 * first write, and `dryRun` writes nothing (the result lists what would be written).
 */
export function applyPlan(root: string, plan: Plan, d: Detected, opts: ApplyOpts): AdoptResult {
  // Resolve every target first: one path that escapes the project stops the run before any write.
  const abs = new Map<string, string>();
  for (const f of plan.files) abs.set(f.path, insideRootForWrite(root, join(root, f.path), f.path));
  if (plan.link)
    abs.set(plan.link.path, insideRootForWrite(root, join(root, plan.link.path), plan.link.path));

  const result: AdoptResult = { written: [], skipped: [] };
  for (const f of plan.files) {
    const p = abs.get(f.path) as string;
    const st = lstatOrUndefined(p);
    if (st && handleExisting(f, p, st, d, opts, result)) continue;
    if (!opts.dryRun) {
      mkdirSync(dirname(p), { recursive: true });
      writeFileSync(p, f.content);
    }
    result.written.push({ path: f.path, note: st ? `${f.note} (overwritten)` : f.note });
  }
  if (plan.link) applyLink(root, plan.link, abs.get(plan.link.path) as string, opts.dryRun, result);
  return result;
}
