import {
  CHECK_IDS,
  type CheckResult,
  DOCUMENT_CHECKS,
  type Location,
  type Problem,
  type Report,
  type Severity,
} from '../types.js';

const SEVERITY_ORDER: Record<Severity, number> = { error: 0, warning: 1, info: 2 };

export function formatLocation(loc: Location | undefined): string {
  if (!loc) return '';
  if (loc.file) return loc.line ? `${loc.file}:${loc.line}` : loc.file;
  if (loc.page) return `p.${loc.page}`;
  return '';
}

const checkIndex = (c: string) => CHECK_IDS.indexOf(c as (typeof CHECK_IDS)[number]);

/**
 * The one reading order every format uses: errors, then warnings, then notes; then by
 * check (in `CHECK_IDS` order); then by file and line, problems without a file last
 * (by page); else as found.
 */
function compareProblems(a: { p: Problem; i: number }, b: { p: Problem; i: number }): number {
  const fa = a.p.location?.file;
  const fb = b.p.location?.file;
  return (
    SEVERITY_ORDER[a.p.severity] - SEVERITY_ORDER[b.p.severity] ||
    checkIndex(a.p.check) - checkIndex(b.p.check) ||
    (fa === undefined ? 1 : 0) - (fb === undefined ? 1 : 0) ||
    (fa ?? '').localeCompare(fb ?? '') ||
    (a.p.location?.line ?? 0) - (b.p.location?.line ?? 0) ||
    (a.p.location?.page ?? 0) - (b.p.location?.page ?? 0) ||
    a.i - b.i
  );
}

/** Problems in reading order (see `compareProblems`). */
export function sortProblems(problems: Problem[]): Problem[] {
  return problems
    .map((p, i) => ({ p, i }))
    .sort(compareProblems)
    .map(({ p }) => p);
}

/** Problems from all checks in reading order (see `compareProblems`). */
export function sortedProblems(report: Report): Problem[] {
  return sortProblems(report.checks.flatMap((c) => c.problems));
}

/** A piece of message text; `code` pieces were inside a matched pair of backticks. */
export interface TextSpan {
  code: boolean;
  text: string;
}

/**
 * Splits text at matched `backtick` pairs (on one line, not empty). A backtick without a
 * partner stays in the text, so it cannot turn the rest of the message into code.
 */
export function codeSpans(s: string): TextSpan[] {
  const out: TextSpan[] = [];
  let last = 0;
  for (const m of s.matchAll(/`([^`\n]+)`/g)) {
    if (m.index > last) out.push({ code: false, text: s.slice(last, m.index) });
    out.push({ code: true, text: m[1] as string });
    last = m.index + m[0].length;
  }
  if (last < s.length) out.push({ code: false, text: s.slice(last) });
  return out;
}

export interface Tally {
  errors: number;
  warnings: number;
  infos: number;
  passed: number;
  skipped: number;
}

export function tally(report: Report): Tally {
  // Problems left out by --max-problems still count.
  const all = report.checks.flatMap((c) => [
    ...c.problems.map((p) => ({ severity: p.severity, count: 1 })),
    ...(c.omitted ?? []),
  ]);
  const count = (s: Severity) =>
    all.filter((p) => p.severity === s).reduce((n, p) => n + p.count, 0);
  return {
    errors: count('error'),
    warnings: count('warning'),
    infos: count('info'),
    passed: report.checks.filter((c) => c.status === 'pass').length,
    skipped: report.checks.filter((c) => c.status === 'skipped').length,
  };
}

/** One-line summary for a check: its own summary, skip reason, or a problem count. */
export function checkLine(c: CheckResult): string {
  if (c.status === 'skipped') return `skipped: ${c.skippedReason ?? 'not run'}`;
  if (c.summary) return c.summary;
  const n = c.problems.filter((p) => p.severity !== 'info').length;
  if (n === 0) return 'no problems';
  return `${n} problem${n === 1 ? '' : 's'}`;
}

/**
 * When every check was skipped, or the document checks were (status `incomplete`), one
 * sentence that says so and why (the first skipped check's reason), so a run that did
 * not look at the document is never mistaken for a pass. Undefined otherwise.
 */
export function notCheckedLine(report: Report): string | undefined {
  if (report.status === 'skipped') {
    const reason = report.checks.find((c) => c.skippedReason)?.skippedReason;
    return `Nothing was checked${reason ? `: ${reason}` : ''}.`;
  }
  if (report.status !== 'incomplete') return undefined;
  const reason = report.checks.find(
    (c) => DOCUMENT_CHECKS.includes(c.check) && c.skippedReason,
  )?.skippedReason;
  return `The PDF and the log were not checked${reason ? `: ${reason}` : ''}. To check only the sources, run the references and venue checks alone.`;
}

export function tallyLine(t: Tally): string {
  const parts = [`${t.errors} to fix`, `${t.warnings} to review`];
  if (t.infos) parts.push(`${t.infos} note${t.infos === 1 ? '' : 's'}`);
  parts.push(`${t.passed} passed`);
  if (t.skipped) parts.push(`${t.skipped} skipped`);
  return parts.join(' · ');
}

/**
 * Whitespace the GitHub Actions runner trims (.NET `TrimStart`) before it looks
 * for a workflow command: every Unicode space, not just blanks and tabs.
 */
export const RUNNER_WHITESPACE =
  '[\\s\\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000\\ufeff\\f\\v]';

/** C0/C1 controls, DEL, and bidirectional overrides/isolates (Trojan Source). */
// biome-ignore lint/suspicious/noControlCharactersInRegex: matching control characters is the point.
const UNSAFE_CHARS = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g;

/**
 * Makes user-derived text (from .tex/.bib/log content) safe for a single output line:
 * line breaks become spaces; other control characters (ESC, NUL, C1 controls such as
 * U+009B CSI) and bidirectional overrides are removed, so the text can neither start a
 * new line (a GitHub workflow command such as `::warning`), emit terminal escape
 * sequences, nor reorder what a reader sees.
 */
export function oneLine(s: string): string {
  return s.replace(/[\r\n\u0085\u2028\u2029]+/g, ' ').replace(UNSAFE_CHARS, '');
}

/** Removes control characters and bidi overrides (see `oneLine`), keeping line breaks. */
export function stripUnsafe(s: string): string {
  return s.replace(UNSAFE_CHARS, '');
}

/** Splits user-derived multi-line text into lines that are each safe (see `oneLine`). */
export function safeLines(s: string): string[] {
  return s.split(/\r\n|[\r\n\u0085\u2028\u2029]/).map(oneLine);
}

const COMMAND_AT_LINE_START = new RegExp(`(^|[\\r\\n])(${RUNNER_WHITESPACE}*?)(::|##\\[)`, 'g');

/**
 * Last line of defence for text printed to CI logs: no line may start with `::` (or
 * `##[`), which GitHub Actions would execute as a workflow command. The runner splits
 * lines at CR as well as LF and trims all Unicode whitespace before matching, so a
 * zero-width space (not whitespace to .NET) is put right before the marker.
 */
export function neutralizeWorkflowCommands(text: string): string {
  // Repeat until stable: a match consumes the terminator that may start the next one.
  let prev: string;
  let out = text;
  do {
    prev = out;
    out = out.replace(COMMAND_AT_LINE_START, '$1$2\u200b$3');
  } while (out !== prev);
  return out;
}
