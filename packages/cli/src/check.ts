import { existsSync, readFileSync, statSync } from 'node:fs';
import { join, posix, relative, resolve } from 'node:path';
import {
  accessibilityCheck,
  analyzeLog,
  attributeBibliography,
  type BibEntry,
  type BibParseIssue,
  CHECK_IDS,
  type CheckId,
  type CheckResult,
  citedKeys,
  citesAll,
  figureOptions,
  hasVenueRules,
  isReviewRoundFile,
  type Locator,
  locateProblems,
  locateQuery,
  MAX_ROUND_BYTES,
  measuredPdfProblems,
  mergeDuplicateFindings,
  mergeOutput,
  missingKeys,
  type PdfFacts,
  type Problem,
  pageOnlyProblems,
  parseBibWithIssues,
  pdfOutputProblems,
  type RefResult,
  type Report,
  refsCheck,
  reportStatus,
  resolveProfile,
  sortProblems,
  statusOf,
  supplementProblems,
  type TexFile,
  UnknownProfileError,
  type VeraPdfResult,
  venueCheck,
  verifyEntries,
} from '@overfull/core';
import { detectVenue } from './adopt.js';
import { FileCache, MemoryCache, refsCacheMode, refsCachePath, symlinkOnPath } from './cache.js';
import { type Config, DEFAULT_IMAGE, loadConfig, requireMain } from './config.js';
import { gitRemoteOwners, gitUserNames } from './git-remote.js';
import { testRefsTiming, UsageError } from './io.js';
import { loadProofback, proofbackLocator } from './locator.js';
import { readPdfFacts } from './pdf.js';
import {
  listFiles,
  listProjectFiles,
  MAX_ENTRIES,
  readAux,
  readIfExists,
  readImages,
  readTexFiles,
  requireRegularFile,
} from './project.js';
import { insideRoot, insideRootOrUndefined, isCI, safeImage } from './safety.js';
import { readSupplement } from './supplement.js';
import { dockerAvailable, dockerImagePresent, which } from './tools.js';
import { type DockerTools, runVeraPdf } from './verapdf.js';
import { VERSION } from './version.js';

export interface CheckOptions {
  /** Project directory (default: process.cwd()). */
  cwd?: string;
  /** Path to overfull.yml (default: <cwd>/overfull.yml if present). */
  config?: string;
  checks?: CheckId[];
  profile?: string;
  /** Main .tex file (overrides overfull.yml and detection). */
  main?: string;
  pdf?: string;
  log?: string;
  aux?: string;
  /** SyncTeX file for source locations of PDF findings (default: `<jobname>.synctex.gz` next to the PDF). */
  synctex?: string;
  /**
   * Maps PDF findings to the source. Default: proofback's locator when the package is
   * installed. `null` turns it off (tests). Injected like pdf.js.
   */
  locator?:
    | ((
        pdf: Uint8Array,
        synctex: Uint8Array,
        sources: Record<string, string>,
      ) => Promise<Locator | undefined>)
    | null;
  bib?: string[];
  offline?: boolean;
  mailto?: string;
  /** Run veraPDF when installed (default true). */
  verapdf?: boolean;
  /** Cache reference lookups (default true): in the user cache dir, or `.overfull/cache` with `projectCache`. */
  cache?: boolean;
  /**
   * Keep the reference cache in `.overfull/cache/refs.json` (`--project-cache`).
   * Also on with `OVERFULL_REFS_CACHE=project`. `references.cache: project` in the
   * project's own overfull.yml is ignored: a project must not vouch for itself.
   */
  projectCache?: boolean;
  /** Skip cached reference answers and ask the indexes again; fresh answers are still stored (`--refresh`). */
  refresh?: boolean;
  /** A supplementary folder or zip to check too (`--supplement`). */
  supplement?: string;
  /** Size limit of the supplement in MB (`--supplement-max-mb`). */
  supplementMaxMb?: number;
  /** Author names to look for in the supplement (`--supplement-author`); git user names are added. */
  supplementAuthors?: string[];
  /**
   * Reference answers kept between runs (`check --watch`), by entry text. An entry
   * whose text has not changed takes its last answer instead of a lookup, even
   * offline; new definitive answers are added. Offline answers and failed lookups
   * are not kept.
   */
  refsMemo?: Map<string, RefResult>;
  /** Called after each entry is looked up. The CLI passes it only on an interactive stderr. */
  progress?: (done: number, total: number) => void;
  /**
   * Where veraPDF and pdffonts run when not installed locally: `auto` (default)
   * uses the Overfull image if Docker has it, `docker` always may (pulling it),
   * `local` never uses Docker.
   */
  engine?: 'auto' | 'local' | 'docker';
  /**
   * Image for veraPDF/pdffonts in Docker. Default $OVERFULL_IMAGE, else the
   * Overfull image; `build.image` in overfull.yml is ignored by `check`.
   */
  image?: string;
  fetch?: typeof fetch;
  env?: Record<string, string | undefined>;
  /** Who runs the check: the GitHub Action never runs veraPDF itself, so its advice differs. */
  runner?: 'cli' | 'action';
}

const skipped = (check: CheckId, reason: string): CheckResult => ({
  check,
  status: 'skipped',
  problems: [],
  skippedReason: reason,
});

interface Inputs {
  config: Config;
  root: string;
  logPath: string;
  pdfPath: string;
  log?: string;
  aux?: string;
  bcf?: string;
  facts?: PdfFacts;
  factsError?: string;
  docker?: DockerTools;
  /** Running in CI: skip reasons must not suggest `overfull build`. */
  ci: boolean;
  /** Project sources, read once on first use (venue, accessibility, citation locations). */
  sources?: {
    files: string[];
    /** The project walk stopped early (see listProjectFiles). */
    truncated: boolean;
    texFiles: TexFile[];
    skipped: { path: string; reason: string }[];
  };
}

function sourcesOf(inp: Inputs): NonNullable<Inputs['sources']> {
  if (!inp.sources) {
    const { files, truncated } = listProjectFiles(inp.root);
    const skipped: { path: string; reason: string }[] = [];
    inp.sources = { files, truncated, texFiles: readTexFiles(inp.root, files, skipped), skipped };
  }
  return inp.sources;
}

/** A project-relative display path with forward slashes. */
const rel = (root: string, abs: string) => relative(root, abs).split('\\').join('/') || '.';

/**
 * A file named explicitly (CLI flag, Action input) that does not exist is a
 * usage error, never a silent skip: a typo would otherwise pass CI.
 */
function missingInputError(
  what: 'pdf' | 'log' | 'aux' | 'bib',
  given: string,
  config: Config,
): UsageError {
  const label = { pdf: 'PDF', log: 'Log file', aux: 'Aux file', bib: 'Bibliography file' }[what];
  let hint = '';
  if (what !== 'bib') {
    const dir = what === 'pdf' ? config.build.outDir : config.build.auxDir;
    const expected = join(dir, `${config.jobname}.${what}`).split('\\').join('/');
    hint =
      ` The jobname is "${config.jobname}" (from ${config.jobnameSource}), so the build writes ${expected}.` +
      ' Check the path and the jobname (`jobname:` in overfull.yml, `$jobname` in .latexmkrc),' +
      ' or build the document before this step.';
  } else hint = ' Check the path (relative to the project directory).';
  return new UsageError(`${label} not found: ${given} (given as \`${what}\`).${hint}`);
}

/**
 * The image `check` may run veraPDF/pdffonts in: `--image`, else $OVERFULL_IMAGE,
 * else the default. Never `build.image` from overfull.yml: the project is
 * untrusted input to `check`, and must not choose code to run.
 */
export function checkImage(opts: Pick<CheckOptions, 'image' | 'env'>): string {
  const env = opts.env ?? process.env;
  if (opts.image) return safeImage(opts.image, '--image');
  if (env.OVERFULL_IMAGE) return safeImage(env.OVERFULL_IMAGE, 'OVERFULL_IMAGE');
  return DEFAULT_IMAGE;
}

/** The image to run veraPDF/pdffonts in when they are not installed, or undefined. */
async function dockerTools(opts: CheckOptions, config: Config): Promise<DockerTools | undefined> {
  const engine = opts.engine ?? 'auto';
  if (engine === 'local') return undefined;
  const env = opts.env ?? process.env;
  if (which('verapdf', env, { allowBatch: true }) && which('pdffonts', env)) return undefined;
  if (!(await dockerAvailable(env))) return undefined;
  const image = checkImage(opts);
  if (engine === 'auto' && !(await dockerImagePresent(image))) return undefined;
  return { image, root: config.root };
}

async function gather(opts: CheckOptions, config: Config, needPdf: boolean): Promise<Inputs> {
  const root = config.root;
  const out = config.build.outDir;
  const aux = config.build.auxDir;
  // Paths from options (CLI flags, Action inputs) must stay inside the project.
  const logAbs = opts.log
    ? insideRoot(root, opts.log, 'Log file')
    : insideRoot(root, join(aux, `${config.jobname}.log`), 'Log file');
  const pdfAbs = opts.pdf
    ? insideRoot(root, opts.pdf, 'PDF')
    : insideRoot(root, join(out, `${config.jobname}.pdf`), 'PDF');
  if (opts.pdf && needPdf && !existsSync(pdfAbs)) throw missingInputError('pdf', opts.pdf, config);
  if (opts.log && !existsSync(logAbs)) throw missingInputError('log', opts.log, config);
  if (opts.aux && !existsSync(insideRoot(root, opts.aux, 'Aux file')))
    throw missingInputError('aux', opts.aux, config);
  for (const b of opts.bib ?? []) {
    if (!existsSync(insideRoot(root, b, 'Bibliography file')))
      throw missingInputError('bib', b, config);
  }
  const inputs: Inputs = {
    config,
    root,
    logPath: rel(root, logAbs),
    pdfPath: rel(root, pdfAbs),
    ci: isCI(opts.env ?? process.env),
  };
  const log = readIfExists(logAbs);
  if (log !== undefined) inputs.log = log;
  const auxText = opts.aux
    ? readIfExists(insideRoot(root, opts.aux, 'Aux file'))
    : readAux(root, config.jobname, aux);
  if (auxText !== undefined) inputs.aux = auxText;
  const bcf = readIfExists(insideRoot(root, join(aux, `${config.jobname}.bcf`), 'Bcf file'));
  if (bcf !== undefined) inputs.bcf = bcf;
  if (needPdf && existsSync(pdfAbs)) requireRegularFile(pdfAbs);
  if (needPdf && existsSync(pdfAbs)) {
    if (opts.verapdf !== false && (opts.checks ?? config.checks).includes('accessibility'))
      inputs.docker = await dockerTools(opts, config);
    try {
      inputs.facts = await readPdfFacts(pdfAbs, inputs.docker ? { docker: inputs.docker } : {});
    } catch (err) {
      inputs.factsError = err instanceof Error ? err.message : String(err);
    }
  }
  return inputs;
}

/** Why a check without its input was skipped; in CI, `overfull build` is not the advice. */
function missingReason(inp: Inputs, path: string): string {
  if (inp.ci)
    return `No ${path} — build the document in an earlier workflow step, or set \`pdf:\`/\`log:\``;
  return `No ${path} — run \`overfull build\` first`;
}

function missingPdfReason(inp: Inputs): string {
  if (inp.factsError) return `Could not read ${inp.pdfPath}: ${inp.factsError}`;
  return missingReason(inp, inp.pdfPath);
}

/** Shared with the browser check, which runs in core only. */
export { mergeOutput };

/**
 * Points errors from typeset bibliography entries at the .bib entry (see core's
 * attributeBibliography). Reads `<jobname>.bbl` and the configured .bib files.
 */
export function bibliographyAttribution(
  config: Config,
  bib: string[] = config.bib,
  texFiles?: TexFile[],
): (problems: Problem[]) => Problem[] {
  const root = config.root;
  const bblRel = join(config.build.auxDir, `${config.jobname}.bbl`).split('\\').join('/');
  const bblAbs = insideRootOrUndefined(root, bblRel);
  let bblText: string | undefined;
  try {
    bblText = bblAbs ? readIfExists(bblAbs) : undefined;
  } catch {
    bblText = undefined;
  }
  if (bblText === undefined) return (p) => p;
  const bibs: { file: string; text: string }[] = [];
  for (const file of bib) {
    const abs = insideRootOrUndefined(root, file);
    try {
      const text = abs ? readIfExists(abs) : undefined;
      if (text !== undefined) bibs.push({ file, text });
    } catch {
      /* not a file: skip */
    }
  }
  const bbl = { path: bblRel.replace(/^\.\//, ''), text: bblText };
  // The .tex sources tell where the bibliography is printed (biblatex reports that line).
  const tex = texFiles ?? readTexFiles(root, listFiles(root));
  return (problems) => attributeBibliography(problems, { bbl, bibs, texFiles: tex });
}

function buildAndOutput(inp: Inputs, wanted: Set<CheckId>): CheckResult[] {
  const out: CheckResult[] = [];
  if (inp.log === undefined) {
    const reason = missingReason(inp, inp.logPath);
    if (wanted.has('build')) out.push(skipped('build', reason));
    if (wanted.has('output')) {
      if (inp.facts) {
        const problems = [
          ...pdfOutputProblems(inp.facts),
          ...measuredPdfProblems(inp.facts, figureOptions(inp.config.profile)),
        ];
        out.push({
          check: 'output',
          status: statusOf(problems),
          problems,
          summary: problems.length
            ? `${problems.length} problem(s) in the PDF text (no log)`
            : 'No "??" or "[?]" in the PDF (no log)',
        });
      } else out.push(skipped('output', reason));
    }
    return out;
  }
  const analyzed = analyzeLog(inp.log, { root: inp.root });
  const attribute = bibliographyAttribution(inp.config, inp.config.bib, sourcesOf(inp).texFiles);
  const build = { ...analyzed.build, problems: attribute(analyzed.build.problems) };
  const output = { ...analyzed.output, problems: attribute(analyzed.output.problems) };
  if (wanted.has('build')) out.push(build);
  if (wanted.has('output'))
    out.push(
      inp.facts
        ? mergeOutput(output, [
            ...pdfOutputProblems(inp.facts),
            ...measuredPdfProblems(inp.facts, figureOptions(inp.config.profile)),
          ])
        : output,
    );
  return out;
}

/**
 * `refs-no-contact`: in CI, lookups with no contact e-mail and no OpenAlex key go to
 * CrossRef's public pool, which rate-limits shared runners.
 */
function noContactNote(
  env: Record<string, string | undefined>,
  opts: CheckOptions,
  contacts: (string | undefined)[],
  entries: number,
): Problem[] {
  if (!isCI(env) || opts.offline || contacts.some(Boolean) || entries === 0) return [];
  return [
    {
      rule: 'refs-no-contact',
      check: 'references',
      severity: 'info',
      message:
        'Reference lookups ran without a contact e-mail: in CI they are slower, and CrossRef may refuse some (HTTP 429)',
      fix: 'Set OVERFULL_MAILTO from a repository variable, `mailto:` on the Action, or `references.mailto` in overfull.yml',
    },
  ];
}

async function references(inp: Inputs, opts: CheckOptions): Promise<CheckResult> {
  const { config, root } = inp;
  const bibFiles = opts.bib ?? config.bib;
  if (bibFiles.length === 0)
    return skipped('references', 'No .bib file found (set `bib:` in overfull.yml)');
  const entries: BibEntry[] = [];
  const parseProblems: Problem[] = [];
  const missingFiles: string[] = [];
  // Paths the user gave (--bib, `bib:`) must be inside the project; paths found
  // inside the main file are only skipped, with a note, when they are not.
  const discovered = !opts.bib && config.bibDiscovered;
  const outside: string[] = [];
  for (const file of bibFiles) {
    const abs = discovered
      ? insideRootOrUndefined(root, file)
      : insideRoot(root, file, 'Bibliography file');
    if (abs === undefined) {
      outside.push(file);
      continue;
    }
    const text = readIfExists(abs);
    if (text === undefined) {
      missingFiles.push(file);
      continue;
    }
    const { entries: es, issues } = parseBibWithIssues(text) as {
      entries: BibEntry[];
      issues: BibParseIssue[];
    };
    for (const e of es) entries.push({ ...e, file });
    for (const i of issues) {
      parseProblems.push({
        rule: 'bib-parse-error',
        check: 'references',
        severity: /^(duplicate field|undefined macro)/.test(i.message) ? 'warning' : 'error',
        message: i.message,
        location: { file, line: i.line },
        ...(i.key ? { data: { key: i.key } } : {}),
      });
    }
  }
  const outsideProblems: Problem[] = outside.map((f) => ({
    rule: 'bib-outside-project',
    check: 'references',
    severity: 'warning',
    message: `References in ${f} were not checked: it is outside the project directory`,
    fix: 'Pass it explicitly with `--bib` from a directory that contains it, or move it into the project.',
    data: { file: f },
  }));
  if (missingFiles.length + outside.length === bibFiles.length) {
    if (!outside.length)
      return skipped('references', `Bibliography not found: ${missingFiles.join(', ')}`);
    return {
      check: 'references',
      status: 'warn',
      problems: outsideProblems,
      summary: `No bibliography inside the project was checked${missingFiles.length ? ` (not found: ${missingFiles.join(', ')})` : ''}`,
    };
  }
  // Read .aux and .bcf separately: each has its own syntax.
  const sources = [inp.aux, inp.bcf].filter((x): x is string => Boolean(x));
  const keys = sources.length ? [...new Set(sources.flatMap((t) => citedKeys(t)))] : undefined;
  // \nocite{*}: every entry is cited, so every entry is verified.
  const citeAll = sources.some((t) => citesAll(t));
  const toVerify = !keys || citeAll ? entries : entries.filter((e) => keys.includes(e.key));
  const extra = [
    ...outsideProblems,
    ...parseProblems,
    ...(keys ? missingKeys(keys, entries, sourcesOf(inp).texFiles) : []),
  ];
  for (const f of missingFiles) {
    extra.push({
      rule: 'bib-file-missing',
      check: 'references',
      severity: 'error',
      message: `Bibliography file not found: ${f}`,
      fix: 'Fix the path in `bib:` (overfull.yml) or in `\\addbibresource`',
    });
  }
  const env = opts.env ?? process.env;
  let cache: FileCache | MemoryCache | undefined;
  if (opts.cache !== false) {
    const mode = refsCacheMode(opts.projectCache, env);
    const path = refsCachePath(root, mode, env);
    const project = mode === 'project';
    if (config.references.cache === 'project' && !project) {
      extra.push({
        rule: 'refs-cache-ignored',
        check: 'references',
        severity: 'info',
        message:
          'Ignored `references.cache: project` in overfull.yml: a project cannot choose to trust its own cache',
        fix: 'Use `--project-cache` or set OVERFULL_REFS_CACHE=project in your environment if you want the cache in .overfull/.',
      });
    }
    const link = project ? symlinkOnPath(root, path) : undefined;
    if (project && isCI(env)) {
      // A project-located cache is repository content: in CI (a pull request, an
      // artifact, a tarball without .git) it must never mark references as verified.
      cache = new MemoryCache();
      if (existsSync(path) || link) {
        extra.push({
          rule: 'refs-cache-ignored',
          check: 'references',
          severity: 'info',
          message: `Ignored ${rel(root, path)}: in CI a reference cache inside the project is not trusted`,
          fix: 'Nothing to do in CI. Keep `.overfull/` out of git (add it to .gitignore).',
        });
      }
    } else if (link) {
      cache = new MemoryCache();
      extra.push({
        rule: 'refs-cache-ignored',
        check: 'references',
        severity: 'info',
        message: `Ignored ${rel(root, path)}: ${rel(root, link)} is a symlink, so the cache may be a file from the repository`,
        fix: 'Replace the symlink with a real directory, or drop `--project-cache` / OVERFULL_REFS_CACHE=project.',
      });
    } else cache = new FileCache(path);
  }
  const mailto = opts.mailto ?? config.references.mailto ?? env.OVERFULL_MAILTO;
  const openalexKey = env.OPENALEX_API_KEY;
  const semanticScholarKey = env.SEMANTIC_SCHOLAR_API_KEY;
  extra.push(...noContactNote(env, opts, [mailto, openalexKey], toVerify.length));
  const refsOptions: Parameters<typeof verifyEntries>[1] = {
    ...(opts.fetch ? { fetch: opts.fetch } : {}),
    ...(mailto ? { mailto } : {}),
    ...(openalexKey ? { openalexKey } : {}),
    ...(semanticScholarKey ? { semanticScholarKey } : {}),
    ...(cache ? { cache } : {}),
    ...(opts.refresh ? { refresh: true } : {}),
    ...(opts.progress ? { onProgress: opts.progress } : {}),
    offline: opts.offline ?? false,
    ignore: config.references.ignore,
    ...(config.references.requireCite ? { requireProvenance: true } : {}),
    // The CLI asks CrossRef about retractions; the core library leaves it off by default.
    checkRetractions: true,
    ...testRefsTiming(env),
  };
  const results = await verifyWithMemo(toVerify, refsOptions, opts.refsMemo);
  cache?.save();
  const result = refsCheck(results, {
    entries: toVerify,
    extra,
    requireProvenance: config.references.requireCite,
    // Open proofback notes on a doubtful reference (reviewer-flagged-reference).
    ...reviewRoundsFor(inp),
    ...(config.references.reportUncited && keys && !citeAll
      ? { reportUncited: true, citedKeys: keys }
      : {}),
  });
  if (!keys) {
    result.summary =
      `${result.summary ?? ''} — all entries checked (no .aux to tell which are cited)`.trim();
  }
  if (result.status === 'skipped' && result.problems.some((p) => p.severity !== 'info')) {
    // Offline: lookups skipped, but missing keys and parse errors still count.
    return { ...result, status: statusOf(result.problems) };
  }
  return result;
}

/** The memo key of an entry: its file and its text exactly as written. */
const memoKey = (e: BibEntry) => JSON.stringify([e.file ?? '', e.raw]);

/** An answer worth keeping for the next run: not offline, not a failed or partial lookup. */
const keepable = (r: RefResult) =>
  r.reason !== 'offline' &&
  r.status !== 'error' &&
  (r.status !== 'unverifiable' || r.reason === 'skipped by author');

/**
 * `verifyEntries`, taking the answers in `memo` for entries whose text has not changed
 * (with the entry's current line) and storing the new answers there.
 */
async function verifyWithMemo(
  entries: BibEntry[],
  refsOptions: Parameters<typeof verifyEntries>[1],
  memo: Map<string, RefResult> | undefined,
): Promise<RefResult[]> {
  if (!memo) return verifyEntries(entries, refsOptions);
  const todo = entries.filter((e) => !memo.has(memoKey(e)));
  const fresh = todo.length ? await verifyEntries(todo, refsOptions) : [];
  todo.forEach((e, i) => {
    const r = fresh[i];
    if (r && keepable(r)) memo.set(memoKey(e), r);
  });
  let next = 0;
  return entries.map((e) => {
    if (todo[next] === e) return fresh[next++] as RefResult;
    const { location: _old, ...kept } = memo.get(memoKey(e)) as RefResult;
    return e.line
      ? { ...kept, location: { line: e.line, ...(e.file ? { file: e.file } : {}) } }
      : kept;
  });
}

/** True when the build log has errors (veraPDF findings on such a PDF are follow-on noise). */
function buildFailed(inp: Inputs, results: CheckResult[]): boolean {
  const build = results.find((r) => r.check === 'build');
  if (build) return build.status === 'fail';
  return inp.log !== undefined && analyzeLog(inp.log, { root: inp.root }).build.status === 'fail';
}

/** How to describe veraPDF not running: only the CLI with Docker could have run it. */
async function verapdfNotRun(
  opts: CheckOptions,
): Promise<NonNullable<Parameters<typeof accessibilityCheck>[1]>['verapdfNotRun']> {
  if (opts.runner === 'action') {
    return {
      couldRun: false,
      message: 'veraPDF did not run in this step',
      fix: 'Full PDF/UA validation needs veraPDF; run the template workflow (Docker) or install veraPDF on the runner',
    };
  }
  const couldRun = opts.engine !== 'local' && (await dockerAvailable(opts.env ?? process.env));
  return { couldRun };
}

async function accessibility(
  inp: Inputs,
  opts: CheckOptions,
  results: CheckResult[],
): Promise<CheckResult> {
  const level = inp.config.profile.accessibility ?? 'recommended';
  if (level === 'off')
    return skipped('accessibility', `Accessibility is off for profile ${inp.config.profile.id}`);
  if (!inp.facts) return skipped('accessibility', missingPdfReason(inp));
  let verapdf: VeraPdfResult | null | undefined;
  if (opts.verapdf !== false)
    verapdf = await runVeraPdf(join(inp.root, inp.pdfPath), opts.env, {
      ...(inp.facts.pdfua !== undefined ? { pdfuaPart: inp.facts.pdfua } : {}),
      ...(inp.docker ? { docker: inp.docker } : {}),
    });
  return accessibilityCheck(inp.facts, {
    verapdf,
    level,
    texFiles: sourcesOf(inp).texFiles,
    buildFailed: buildFailed(inp, results),
    ...(verapdf === null ? { verapdfNotRun: await verapdfNotRun(opts) } : {}),
  });
}

/** `<main>.bbl` for the arXiv checks (its biblatex format line), when the project has it. */
function arxivBbl(config: Config, files: string[]): { bbl?: { path: string; text: string } } {
  if (!config.profile.arxiv) return {};
  const path = config.main.replace(/\.tex$/i, '.bbl');
  if (!files.includes(path)) return {};
  const abs = insideRootOrUndefined(config.root, path);
  try {
    const text = abs ? readIfExists(abs) : undefined;
    return text === undefined ? {} : { bbl: { path, text } };
  } catch {
    return {};
  }
}

/** The proofback round files, for review-records-in-source (only where the rule runs). */
function reviewRounds(
  config: Config,
  files: string[],
  always = false,
): { reviewRounds?: { path: string; text: string }[] } {
  const p = config.profile;
  if (!always && (p.reviewRecords === 'ignore' || !(p.arxiv || p.anonymous))) return {};
  const rounds: { path: string; text: string }[] = [];
  for (const path of files.filter(isReviewRoundFile).slice(0, 50)) {
    const abs = insideRootOrUndefined(config.root, path);
    try {
      if (!abs || statSync(abs).size > MAX_ROUND_BYTES) continue;
      const text = readIfExists(abs);
      if (text !== undefined) rounds.push({ path, text });
    } catch {
      /* unreadable: the rule still reports .proofback/ as a warning */
    }
  }
  return rounds.length ? { reviewRounds: rounds } : {};
}

/** The round files and sources for `reviewer-flagged-reference`; none when there is no `.proofback/`. */
function reviewRoundsFor(inp: Inputs): {
  reviewRounds?: { path: string; text: string }[];
  texFiles?: TexFile[];
} {
  const { files, texFiles } = sourcesOf(inp);
  const rounds = reviewRounds(inp.config, files, true);
  return rounds.reviewRounds ? { ...rounds, texFiles } : {};
}

function venue(inp: Inputs): CheckResult {
  const { config } = inp;
  // Without the PDF and without the main file there is no document to judge: .tex files
  // lying around (a folder of templates, a parent directory) are not this project.
  if (!inp.facts && !existsSync(join(config.root, config.main)))
    return skipped('venue', missingPdfReason(inp));
  const { files, truncated, texFiles, skipped: skippedFiles } = sourcesOf(inp);
  const result = venueCheck(config.profile, {
    ...(inp.facts ? { facts: inp.facts } : {}),
    ...(inp.aux !== undefined ? { aux: inp.aux } : {}),
    ...(inp.log !== undefined ? { log: inp.log } : {}),
    texFiles,
    files,
    main: config.main,
    ...arxivBbl(config, files),
    ...reviewRounds(config, files),
    ...(config.profile.anonymous
      ? {
          repoOwners: gitRemoteOwners(config.root),
          gitUserNames: gitUserNames(config.root),
          images: readImages(config.root, files, inp.pdfPath),
        }
      : {}),
  });
  // A profile without venue rules says so; building the PDF would not change that.
  if (result.status === 'skipped' && !inp.facts && hasVenueRules(config.profile))
    return skipped('venue', missingPdfReason(inp));
  if (skippedFiles.length) {
    result.problems.push(
      ...skippedFiles.map(
        (f): Problem => ({
          rule: 'tex-file-skipped',
          check: 'venue',
          severity: 'info',
          message: `${f.path} was not read: ${f.reason}`,
          location: { file: f.path },
        }),
      ),
    );
  }
  if (truncated) {
    result.problems.push(truncatedProblem());
    result.status = statusOf(result.problems);
  }
  return result;
}

/** Adds the supplement findings to the venue result (creating it when the venue check did not run). */
function addSupplement(results: CheckResult[], root: string, opts: CheckOptions): void {
  const read = readSupplement(resolve(opts.cwd ?? process.cwd(), opts.supplement as string));
  const problems =
    'problem' in read
      ? [read.problem]
      : supplementProblems(read.entries, {
          ...(opts.supplementMaxMb !== undefined
            ? { maxBytes: opts.supplementMaxMb * 1_000_000 }
            : {}),
          authors: [...(opts.supplementAuthors ?? []), ...gitUserNames(root)],
        });
  let result = results.find((r) => r.check === 'venue');
  if (!result) {
    result = { check: 'venue', status: 'pass', problems: [] };
    results.push(result);
  }
  if (result.status === 'skipped') {
    delete result.skippedReason;
    result.status = 'pass';
  }
  result.problems.push(...problems);
  result.status = statusOf(result.problems);
}

/** The project walk stopped early: say so, never pass on a partial read in silence. */
function truncatedProblem(): Problem {
  return {
    rule: 'project-files-truncated',
    check: 'venue',
    severity: 'warning',
    message: `The project folder has more than ${MAX_ENTRIES} files and folders; Overfull read the ones nearest the top, so sources deeper down may not be checked`,
    fix: 'Move data sets, environments and build output out of the project folder, or run Overfull in the folder that holds the paper',
  };
}

/**
 * Gives page-only PDF findings a source file and line through the locator, when a
 * SyncTeX file and the locator are there. Otherwise the results stay as they are,
 * with one info note (`pdf-source-unlocated`) that names what was missing.
 */
async function locateSources(
  inp: Inputs,
  results: CheckResult[],
  opts: CheckOptions,
  cwd: string,
): Promise<void> {
  if (opts.locator === null) return;
  const report = { checks: results } as Report;
  const asked = pageOnlyProblems(report).filter((p) => locateQuery(p));
  if (!asked.length) return;
  const pdfDir = posix.dirname(inp.pdfPath);
  const jobname = posix.basename(inp.pdfPath).replace(/\.pdf$/i, '');
  const synctexRel = opts.synctex
    ? relative(inp.root, resolve(cwd, opts.synctex)).split('\\').join('/')
    : posix.join(pdfDir, `${jobname}.synctex.gz`);
  const note = (missing: string, why: string) => {
    const host =
      results.find((r) => r.check === 'output') ??
      results.find((r) => r.problems.includes(asked[0] as Problem));
    host?.problems.push({
      rule: 'pdf-source-unlocated',
      check: host.check,
      severity: 'info',
      message: `${asked.length} PDF finding${asked.length === 1 ? ' has' : 's have'} a page only: ${missing}`,
      fix: why,
      data: { missing },
    });
  };
  const synctexAbs = insideRootOrUndefined(inp.root, synctexRel);
  if (!synctexAbs || !existsSync(synctexAbs)) {
    note(
      `no SyncTeX file (${synctexRel})`,
      'Build with `overfull build` (it passes `-synctex=1`), or pass `--synctex <file>`.',
    );
    return;
  }
  try {
    const pdf = new Uint8Array(readFileSync(join(inp.root, inp.pdfPath)));
    const synctex = new Uint8Array(readFileSync(synctexAbs));
    const sources = Object.fromEntries(sourcesOf(inp).texFiles.map((f) => [f.path, f.content]));
    const make =
      opts.locator ??
      (async (p: Uint8Array, s: Uint8Array, src: Record<string, string>) => {
        const pb = await loadProofback();
        return pb ? proofbackLocator(pb, p, s, src) : undefined;
      });
    const locator = await make(pdf, synctex, sources);
    if (!locator) {
      note(
        'proofback is not installed',
        'Install proofback (https://github.com/Amet13/proofback) next to overfull; it maps a PDF position to the source with the SyncTeX file.',
      );
      return;
    }
    await locateProblems(report, locator);
  } catch {
    // The error text is not shown: it can quote the PDF or the sources (`--json`, SARIF
    // and CI logs would carry it). OVERFULL_DEBUG=1 gives a stack trace elsewhere.
    note(
      'the locator failed',
      'The findings keep their page. Report this with the PDF and SyncTeX file if it repeats.',
    );
  }
}

/**
 * Without overfull.yml, the venue profile `init --here` would choose: from the venue's
 * style or class files in the project, so a NeurIPS paper is checked as one and not as
 * `generic`, which checks almost nothing. Returns how it was chosen, for the report.
 */
function assumeVenue(config: Config): string {
  const found = detectVenue(config.root, config.main);
  if (found.profile !== config.profile.id) {
    config.profile = resolveProfile({ ...config.venue, extends: found.profile });
    config.checks = config.profile.checks ?? [...CHECK_IDS];
  }
  return found.how;
}

/** Runs the selected checks on a project and returns the Report. Used by `overfull check` and the Action. */
export async function runCheck(opts: CheckOptions = {}): Promise<Report> {
  const cwd = opts.cwd ?? process.cwd();
  const env = opts.env ?? process.env;
  const config = loadConfig(cwd, opts.config, env, opts.main ? { main: opts.main } : {});
  if (opts.profile) {
    try {
      config.profile = resolveProfile({ ...config.venue, extends: opts.profile });
    } catch (err) {
      if (err instanceof UnknownProfileError) throw new UsageError(err.message);
      throw err;
    }
  }
  const profileHow = config.file || opts.profile ? undefined : assumeVenue(config);
  const selected = opts.checks ?? config.checks;
  const wanted = new Set(selected);
  // A references-only run reads .bib files and does not need to know the main file.
  if (selected.some((c) => c !== 'references')) requireMain(config);
  const needPdf = ['output', 'accessibility', 'venue'].some((c) => wanted.has(c as CheckId));
  const inp = await gather({ ...opts, env }, config, needPdf);
  const results: CheckResult[] = [...buildAndOutput(inp, wanted)];
  if (wanted.has('references')) results.push(await references(inp, { ...opts, env }));
  if (wanted.has('accessibility'))
    results.push(await accessibility(inp, { ...opts, env }, results));
  if (wanted.has('venue')) results.push(venue(inp));
  if (opts.supplement) addSupplement(results, config.root, opts);
  results.sort((a, b) => CHECK_IDS.indexOf(a.check) - CHECK_IDS.indexOf(b.check));
  mergeDuplicateFindings(results);
  await locateSources(inp, results, opts, cwd);
  for (const r of results) r.problems = sortProblems(r.problems);
  const target = existsSync(join(config.root, inp.pdfPath)) ? inp.pdfPath : config.main;
  return {
    tool: 'overfull',
    version: VERSION,
    target,
    ...(config.file
      ? {}
      : {
          assumed: {
            main: config.main,
            mainSource: config.mainSource,
            jobname: config.jobname,
            profile: config.profile.id,
            ...(profileHow ? { profileHow } : {}),
            bib: config.bib,
          },
        }),
    status: reportStatus(results),
    checks: results,
  };
}

/**
 * The file SARIF results without a source file point at: the project's main
 * file when it exists (GitHub shows only results that have a location).
 */
export function sarifFallbackFile(
  cwd: string,
  env: Record<string, string | undefined>,
  configPath?: string,
  main?: string,
): string | undefined {
  try {
    const cfg = loadConfig(cwd, configPath, env, main ? { main } : {});
    return existsSync(join(cfg.root, cfg.main)) ? cfg.main : undefined;
  } catch {
    return undefined;
  }
}

/** Exit code for a report: 1 when it fails the `failOn` threshold, or nothing or not the document was checked. */
export function exitCodeFor(report: Report, failOn: 'error' | 'warning' | 'never'): number {
  if (failOn === 'never') return 0;
  if (report.status === 'fail' || report.status === 'skipped' || report.status === 'incomplete')
    return 1;
  if (failOn === 'warning' && report.status === 'warn') return 1;
  return 0;
}
