import type { Problem } from '../types.js';
import { authorNames, simpleMacros } from './anonymity.js';
import { findCommands, readGroup } from './tex.js';
import type { TexFile, VenueContext } from './types.js';

const ANON = /anonym|blind|submission|paper\s*id|author\s*names?\s*(hidden|withheld)/i;

/** Longest macro name chain followed when a `pdfauthor` value is a macro. */
const MAX_HOPS = 4;

/** The value of `pdfauthor=...` in a key-value list, or undefined. */
function pdfauthorValue(list: string): string | undefined {
  const m = /(?<![A-Za-z])pdfauthor\s*=\s*/i.exec(list);
  if (!m) return undefined;
  const at = m.index + m[0].length;
  if (list[at] === '{') return readGroup(list, at)?.value;
  const end = list.indexOf(',', at);
  return (end < 0 ? list.slice(at) : list.slice(at, end)).trim();
}

/** Text a `pdfauthor` value stands for: macros known to the sources are expanded, markup dropped. */
function resolve(value: string, macros: Map<string, string>): string {
  let text = value;
  for (let hop = 0; hop < MAX_HOPS; hop++) {
    const next = text.replace(
      /\\([A-Za-z@]+)\b/g,
      (whole, name: string) => macros.get(name) ?? whole,
    );
    if (next === text) break;
    text = next;
  }
  return text
    .replace(/\\[A-Za-z@]+\*?/g, ' ')
    .replace(/[{}$^_~&]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

/**
 * `anonymity-pdfauthor-source`: `pdfauthor` given in the sources (`\hypersetup`, hyperref
 * options, `\pdfinfo`) names someone, directly or through a macro such as `\newcommand{\me}{...}`.
 * It is what the PDF will carry, so it is reported without the PDF.
 */
export function pdfauthorSourceProblems(files: TexFile[]): Problem[] {
  const uses = findCommands(files, ['hypersetup', 'usepackage', 'pdfinfo', 'RequirePackage']);
  if (!uses.length) return [];
  const macros = simpleMacros(files);
  const problems: Problem[] = [];
  for (const use of uses) {
    let value: string | undefined;
    if (use.name === 'pdfinfo') value = /\/Author\s*\(([^)]*)\)/.exec(use.arg)?.[1];
    else if (use.name === 'hypersetup') value = pdfauthorValue(use.arg);
    else if (use.arg.split(',').some((p) => p.trim() === 'hyperref') && use.optional)
      value = pdfauthorValue(use.optional);
    if (value === undefined) continue;
    const text = resolve(value, macros);
    if (!text || ANON.test(text) || !/\p{L}{2,}/u.test(text)) continue;
    problems.push({
      rule: 'anonymity-pdfauthor-source',
      check: 'venue',
      severity: 'error',
      message: `\`pdfauthor\` is set to "${text.slice(0, 60)}${text.length > 60 ? '…' : ''}" in the sources`,
      location: { file: use.file, line: use.line },
      fix: 'Set `pdfauthor={Anonymous}` (or remove it) for the review version',
      data: { author: text },
    });
  }
  return problems;
}

/** Name parts that are too short or too common to point at a person. */
const MIN_PART = 4;

/** Lower-case letter runs of a file stem, splitting on separators and camelCase. */
function stemParts(path: string): string[] {
  const stem = (path.split(/[\\/]/).pop() ?? '').replace(/\.[A-Za-z0-9]{2,5}$/, '');
  return stem
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .split(/[^A-Za-z]+/)
    .map((p) => p.toLowerCase())
    .filter(Boolean);
}

/**
 * `anonymity-figure-filename`: an included figure whose file name contains a part of an
 * `\author` name (`smith_fig2.pdf`, `Lopez-ablation.png`). The name shows in the submission
 * bundle and in PDF viewers that list attachments or link targets.
 */
export function figureFilenameProblems(ctx: VenueContext): Problem[] {
  const files = ctx.texFiles ?? [];
  const names = authorNames(files);
  if (!names.length) return [];
  const parts = new Set(
    names.flatMap((n) =>
      n
        .toLowerCase()
        .split(/[^\p{L}]+/u)
        .filter((p) => p.length >= MIN_PART),
    ),
  );
  if (!parts.size) return [];
  const problems: Problem[] = [];
  for (const use of findCommands(files, ['includegraphics'])) {
    const hit = stemParts(use.arg).find((p) => parts.has(p));
    if (!hit) continue;
    problems.push({
      rule: 'anonymity-figure-filename',
      check: 'venue',
      severity: 'warning',
      message: `Figure file name "${use.arg.trim()}" contains the author name "${hit}"`,
      location: { file: use.file, line: use.line },
      fix: 'Rename the figure file (for example `fig_ablation.pdf`) and update the `\\includegraphics` path',
      data: { name: hit },
    });
  }
  return problems;
}
