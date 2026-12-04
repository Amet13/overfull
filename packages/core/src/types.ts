/**
 * Shared result model for every Overfull check.
 *
 * Every check (build log, output, references, accessibility, venue) reports
 * `Problem`s grouped into a `CheckResult`. Reporters (terminal, JSON, Markdown,
 * GitHub annotations) only ever see this model, so a person, a CI job and an
 * AI agent all receive the same facts.
 */

export type Severity = 'error' | 'warning' | 'info';

/** The five checks Overfull runs. Order here is the order reports use. */
export const CHECK_IDS = ['build', 'output', 'references', 'accessibility', 'venue'] as const;
export type CheckId = (typeof CHECK_IDS)[number];

export type CheckStatus = 'pass' | 'warn' | 'fail' | 'skipped';

/**
 * Where a problem is: the location object of Interop v1 (docs/interop.md), shared with
 * proofback. Every field is optional; a check leaves out what it does not know.
 * `column` needs `line`, `end_line` needs `line`, `end_column` needs `end_line`.
 */
export interface Location {
  /** Path relative to the project root, forward slashes. */
  file?: string;
  /** 1-based source line. */
  line?: number;
  /** 1-based column of the start, in Unicode code points. */
  column?: number;
  /** 1-based line of the end, at least `line`. */
  end_line?: number;
  /** 1-based column just after the last character (exclusive), in code points. */
  end_column?: number;
  /** 1-based PDF page. */
  page?: number;
}

/** The major version of the JSON shapes (`schema_version` in each `--json` object). */
export const JSON_SCHEMA_VERSION = 1;

/** 1-based column, in code points, of the UTF-16 offset `index` in `line`. */
export function codePointColumn(line: string, index: number): number {
  return [...line.slice(0, index)].length + 1;
}

export interface Problem {
  /** Stable kebab-case rule id, e.g. `undefined-control-sequence`. Never renamed once released. */
  rule: string;
  check: CheckId;
  severity: Severity;
  /** One line, plain language, no trailing period needed. */
  message: string;
  location?: Location;
  /** Why it happened. Plain text; inline code in `backticks`. */
  detail?: string;
  /** What to do. Plain text; inline code in `backticks`. */
  fix?: string;
  /** Number of follow-on problems hidden under this one (log cascades). */
  related?: number;
  /** Raw evidence (log lines, bib entry), for humans who want to dig in. */
  evidence?: string;
  /** Machine-readable extras for agents (keys, labels, measurements). */
  data?: Record<string, unknown>;
}

export interface CheckResult {
  check: CheckId;
  status: CheckStatus;
  problems: Problem[];
  /** Short human summary, e.g. "28 of 31 references verified". */
  summary?: string;
  /** Present when status is `skipped`. */
  skippedReason?: string;
  /** Counters for summaries, e.g. { verified: 28, notFound: 1 }. */
  stats?: Record<string, number>;
  /**
   * Problems left out of `problems` by `--max-problems` (`limitProblems`): per rule,
   * how many and their severity. The status still counts them.
   */
  omitted?: { rule: string; severity: Severity; count: number }[];
}

export interface Report {
  tool: 'overfull';
  version: string;
  /** What was checked, e.g. `thesis.pdf`. */
  target?: string;
  /** Present when there was no overfull.yml: what the run assumed. */
  assumed?: {
    main: string;
    /** How the main file was chosen: `--main`, `main.tex`, `detected` (the only or the built document) or `default`. */
    mainSource: string;
    jobname: string;
    profile: string;
    /** How the profile was chosen: from the venue's style files, a thesis class, or neither. */
    profileHow?: string;
    bib: string[];
  };
  /**
   * `skipped`: every check was skipped, so nothing was checked. `incomplete`: some
   * checks ran, but none of the document checks (no log, no PDF). Neither is a pass.
   */
  status: ReportStatus;
  checks: CheckResult[];
}

/** A check status, or `incomplete` (see `reportStatus`). */
export type ReportStatus = CheckStatus | 'incomplete';

/** The checks that read the built document (the log and the PDF). */
export const DOCUMENT_CHECKS: readonly CheckId[] = ['build', 'output', 'accessibility'];

/** Documentation for one rule. Drives `overfull explain`, the website and the agent skills. */
export interface RuleInfo {
  id: string;
  check: CheckId;
  severity: Severity;
  title: string;
  /** One or two sentences: what it means. */
  summary: string;
  /** Default fix advice. */
  fix: string;
  /** Optional minimal LaTeX that triggers the rule (corpus case id, if one exists). */
  corpus?: string;
}

/** Computes a CheckResult status from its problems. */
export function statusOf(problems: Problem[]): Exclude<CheckStatus, 'skipped'> {
  if (problems.some((p) => p.severity === 'error')) return 'fail';
  if (problems.some((p) => p.severity === 'warning')) return 'warn';
  return 'pass';
}

/**
 * Computes the overall report status. Skipped checks are ignored, unless every check
 * was skipped: then nothing was checked and the status is `skipped`, not `pass`. When
 * the document checks that were asked for were all skipped (no log, no PDF), the
 * status is `incomplete` instead of `pass` or `warn`; a failure still reads `fail`.
 */
export function reportStatus(checks: CheckResult[]): ReportStatus {
  const skipped = (c: CheckResult) => c.status === 'skipped';
  if (checks.length > 0 && checks.every(skipped)) return 'skipped';
  if (checks.some((c) => c.status === 'fail')) return 'fail';
  const document = checks.filter((c) => DOCUMENT_CHECKS.includes(c.check));
  if (document.length > 0 && document.every(skipped)) return 'incomplete';
  if (checks.some((c) => c.status === 'warn')) return 'warn';
  return 'pass';
}
