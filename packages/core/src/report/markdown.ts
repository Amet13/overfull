import type { Problem, Report } from '../types.js';
import { limitProblems, omittedLines } from './limit.js';
import {
  checkLine,
  codeSpans,
  formatLocation,
  neutralizeWorkflowCommands,
  notCheckedLine,
  oneLine,
  sortedProblems,
  tally,
  tallyLine,
} from './shared.js';

const STATUS_TEXT = { pass: 'pass', warn: 'warn', fail: 'fail', skipped: 'skipped' } as const;

function escapeHtml(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** Escapes plain text for Markdown (and HTML), collapsing newlines. */
export function escapeMarkdown(s: string): string {
  return escapeHtml(oneLine(s)).replace(/([\\`*_{}[\]|~#])/g, '\\$1');
}

/** Renders text whose `backtick` pairs are code: code becomes <code>, the rest is escaped. */
function inline(s: string): string {
  return codeSpans(oneLine(s))
    .map((span) =>
      span.code
        ? `<code>${escapeHtml(span.text).replace(/\|/g, '&#124;')}</code>`
        : escapeMarkdown(span.text),
    )
    .join('');
}

function problemItem(p: Problem): string {
  const loc = formatLocation(p.location);
  const head = `- **${p.severity}**${loc ? ` <code>${escapeHtml(oneLine(loc))}</code>` : ''} ${inline(p.message)} <sub>${escapeHtml(oneLine(p.rule))}</sub>`;
  const sub: string[] = [];
  if (p.detail) sub.push(`  - Why: ${inline(p.detail)}`);
  if (p.fix) sub.push(`  - Fix: ${inline(p.fix)}`);
  return [head, ...sub].join('\n');
}

/** Entries listed by key, at most this many; the rest are counted. */
const MAX_VOUCHED = 20;

/**
 * The entries the author vouched for (`note = {overfull: author-provided}`) that no index
 * confirmed, in one line a reviewer sees without opening the details: the note is a
 * person's word, and an agent can write it too.
 */
function vouchedLine(report: Report): string | undefined {
  const vouched = report.checks
    .flatMap((c) => c.problems)
    .filter((p) => p.data?.authorProvided === true);
  if (!vouched.length) return undefined;
  const items = vouched.slice(0, MAX_VOUCHED).map((p) => {
    const loc = formatLocation(p.location);
    return `<code>${escapeHtml(oneLine(String(p.data?.key ?? '')))}</code>${loc ? ` (${escapeHtml(oneLine(loc))})` : ''}`;
  });
  const more = vouched.length - items.length;
  return `**Vouched for by the author, not verified (${vouched.length}):** ${items.join(', ')}${more > 0 ? `, and ${more} more` : ''}. Check them by hand before submission.`;
}

/**
 * Problems of one rule listed per check before the rest are counted. A summary is read,
 * not searched: 1,600 undefined references in a draft say no more than their first 20.
 */
export const MARKDOWN_PER_RULE = 20;

/**
 * GitHub keeps at most 1 MiB of a step's job summary and shows nothing of a larger one.
 * The Markdown stops listing items before this many bytes, which leaves room to spare.
 */
export const MARKDOWN_MAX_BYTES = 900_000;

export interface MarkdownOptions {
  /** At most this many problems of each rule in each check; the rest are counted. 0 lists all. */
  perRule?: number;
  /** Stop listing items before the text reaches this many bytes of UTF-8. */
  maxBytes?: number;
  /**
   * Where every item can be read, said when items are left out for lack of room, as text
   * whose `backtick` pairs are code: "Every item is in `overfull-report.html`."
   */
  fullReport?: string;
}

/** Room kept for what follows the last item: closing tags and the line on what was left out. */
const TAIL_BYTES = 2_000;

const encoder = new TextEncoder();
const bytes = (s: string) => encoder.encode(s).length;

/** Every problem the report found, including those a limit left out and counted. */
function problemCount(report: Report): number {
  return report.checks.reduce(
    (n, c) => n + c.problems.length + (c.omitted ?? []).reduce((m, o) => m + o.count, 0),
    0,
  );
}

/**
 * Markdown for GitHub job summaries and PR comments: at most `perRule` problems of a rule
 * per check, and never more than `maxBytes`. Statuses and counts are those of the full
 * report.
 */
export function formatMarkdown(report: Report, opts: MarkdownOptions = {}): string {
  const shown = limitProblems(report, opts.perRule ?? MARKDOWN_PER_RULE);
  const budget = (opts.maxBytes ?? MARKDOWN_MAX_BYTES) - TAIL_BYTES;
  const out: string[] = [];
  const target = report.target ? ` — ${escapeMarkdown(report.target)}` : '';
  const word = report.status === 'skipped' ? 'NOTHING CHECKED' : report.status.toUpperCase();
  out.push(`## Overfull preflight: ${word}${target}`, '');
  const why = notCheckedLine(report);
  if (why) out.push(inline(why), '');
  out.push('| Check | Status | Summary |', '| --- | --- | --- |');
  for (const c of report.checks) {
    out.push(`| ${c.check} | ${STATUS_TEXT[c.status]} | ${inline(checkLine(c))} |`);
  }
  out.push('', tallyLine(tally(report)), '');
  const vouched = vouchedLine(report);
  if (vouched) out.push(vouched, '');
  let size = bytes(out.join('\n'));
  const add = (line: string) => {
    out.push(line);
    size += bytes(line) + 1;
  };
  // Problems listed, or counted on an "N more" line: the rest were left out for room.
  let told = 0;
  let full = false;
  const problems = sortedProblems(shown);
  for (const c of shown.checks) {
    const mine = problems.filter((p) => p.check === c.check);
    const more = omittedLines(c, (rule) => `\`${rule}\``);
    if (mine.length === 0 && more.length === 0) continue;
    const open = mine.some((p) => p.severity === 'error') ? ' open' : '';
    const head = `<details${open}><summary><b>${c.check}</b>: ${mine.length} item${mine.length === 1 ? '' : 's'}</summary>`;
    if (full || size + bytes(head) > budget) {
      full = true;
      break;
    }
    add(head);
    add('');
    for (const p of mine) {
      const item = problemItem(p);
      if (size + bytes(item) > budget) {
        full = true;
        break;
      }
      add(item);
      told++;
    }
    if (!full) {
      for (const l of more) add(`- … ${l}`);
      told += (c.omitted ?? []).reduce((n, o) => n + o.count, 0);
    }
    add('');
    add('</details>');
    add('');
    if (full) break;
  }
  const left = problemCount(report) - told;
  if (full && left > 0) {
    const where = opts.fullReport ?? '`overfull check --json` lists every item.';
    out.push(
      `**${left} more item${left === 1 ? '' : 's'} not listed:** GitHub shows a job summary only up to 1 MiB. ${inline(where)}`,
    );
  }
  return `${neutralizeWorkflowCommands(out.join('\n').trimEnd())}\n`;
}
