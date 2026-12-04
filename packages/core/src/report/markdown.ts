import type { Problem, Report } from '../types.js';
import { omittedLines } from './limit.js';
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

/** Markdown for GitHub job summaries and PR comments. */
export function formatMarkdown(report: Report): string {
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
  const problems = sortedProblems(report);
  for (const c of report.checks) {
    const mine = problems.filter((p) => p.check === c.check);
    const more = omittedLines(c, (rule) => `\`${rule}\``);
    if (mine.length === 0 && more.length === 0) continue;
    const open = mine.some((p) => p.severity === 'error') ? ' open' : '';
    out.push(
      `<details${open}><summary><b>${c.check}</b>: ${mine.length} item${mine.length === 1 ? '' : 's'}</summary>`,
      '',
    );
    for (const p of mine) out.push(problemItem(p));
    for (const l of more) out.push(`- … ${l}`);
    out.push('', '</details>', '');
  }
  return `${neutralizeWorkflowCommands(out.join('\n').trimEnd())}\n`;
}
