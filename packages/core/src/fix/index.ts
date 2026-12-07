/**
 * Mechanical fixes for build problems: a fixer turns one problem into exact edits of
 * the source, or says why it cannot. No fixer touches a `.bib` file, uses the network or
 * guesses what the author meant. `overfull fix` shows the edits as a diff first.
 */
import type { Problem } from '../types.js';
import { ALIGN, classify, MATH, RAW } from './scan.js';

/** One replacement in one file: `old` must still be at `start` when it is applied. */
export interface Edit {
  /** Path relative to the project root. */
  file: string;
  /** UTF-16 offsets, `end` exclusive. */
  start: number;
  end: number;
  old: string;
  new: string;
}

export interface Patch {
  rule: string;
  file: string;
  line: number;
  edits: Edit[];
  /** The edits as a unified diff against the original file. */
  diff: string;
}

export interface Skipped {
  rule: string;
  /** Why there is no change: `no mechanical fix` or what stopped a fixer. */
  reason: string;
  count: number;
}

export const NO_FIX = 'no mechanical fix';

/** What a fixer needs: the file text and the 1-based line of the problem. */
type Fixer = (src: string, line: number) => { start: number; end: number; text: string }[] | string;

/** Offsets of the line `n` (1-based) of `src`, without its line break. */
function lineRange(src: string, n: number): { from: number; to: number } | undefined {
  let from = 0;
  for (let k = 1; k < n; k++) {
    const nl = src.indexOf('\n', from);
    if (nl < 0) return undefined;
    from = nl + 1;
  }
  const nl = src.indexOf('\n', from);
  return { from, to: nl < 0 ? src.length : nl };
}

/** Escapes each `char` that is running text on the problem's line. */
function escapeInText(char: '&' | '_', skip: number): Fixer {
  return (src, line) => {
    const range = lineRange(src, line);
    if (!range) return 'the line is not in the file';
    const flags = classify(src);
    const edits: { start: number; end: number; text: string }[] = [];
    for (let k = range.from; k < range.to; k++) {
      if (src[k] !== char || ((flags[k] as number) & skip) !== 0) continue;
      if (src[k - 1] === '\\') continue;
      edits.push({ start: k, end: k + 1, text: `\\${char}` });
    }
    return edits.length ? edits : `no \`${char}\` in running text on that line`;
  };
}

const FIXERS: Record<string, Fixer> = {
  'misplaced-alignment-tab': escapeInText('&', RAW | MATH | ALIGN),
  'missing-dollar': escapeInText('_', RAW | MATH),
};

/** The rules that have a fixer. */
export const fixableRules = (): string[] => Object.keys(FIXERS);

/** A unified diff of `from` and `to`, which have the same number of lines. */
export function unifiedDiff(file: string, from: string, to: string, context = 3): string {
  const a = from.split('\n');
  const b = to.split('\n');
  // A final line break is not an empty last line.
  if (a.at(-1) === '' && b.at(-1) === '') {
    a.pop();
    b.pop();
  }
  const changed: number[] = [];
  for (let k = 0; k < a.length; k++) if (a[k] !== b[k]) changed.push(k);
  if (!changed.length) return '';
  const out = [`--- a/${file}`, `+++ b/${file}`];
  let k = 0;
  while (k < changed.length) {
    let last = changed[k] as number;
    let n = k + 1;
    while (n < changed.length && (changed[n] as number) - last <= 2 * context)
      last = changed[n++] as number;
    const first = changed[k] as number;
    const start = Math.max(0, first - context);
    const end = Math.min(a.length - 1, last + context);
    out.push(`@@ -${start + 1},${end - start + 1} +${start + 1},${end - start + 1} @@`);
    for (let r = start; r <= end; r++) {
      if (a[r] === b[r]) out.push(` ${a[r]}`);
      else out.push(`-${a[r]}`, `+${b[r]}`);
    }
    k = n;
  }
  return `${out.join('\n')}\n`;
}

/** The text with `edits` applied (all of one file, not overlapping), or undefined if one no longer fits. */
export function applyEdits(src: string, edits: Edit[]): string | undefined {
  const sorted = [...edits].sort((x, y) => x.start - y.start);
  let out = '';
  let at = 0;
  for (const e of sorted) {
    if (e.start < at || src.slice(e.start, e.end) !== e.old) return undefined;
    out += src.slice(at, e.start) + e.new;
    at = e.end;
  }
  return out + src.slice(at);
}

export interface Proposal {
  patches: Patch[];
  skipped: Skipped[];
  /** Problems a patch covers, by reference. */
  fixed: Problem[];
}

/**
 * Patches for the problems that have a fixer. `read` gives a file's text (undefined when
 * it cannot be read, for a path outside the project or one that is not a plain file).
 * One patch per rule and line; the problems it covers are in `fixed`.
 */
export function proposeFixes(
  problems: Problem[],
  read: (file: string) => string | undefined,
): Proposal {
  const patches: Patch[] = [];
  const fixed: Problem[] = [];
  const skipped = new Map<string, Skipped>();
  const skip = (rule: string, reason: string) => {
    const key = `${rule}\0${reason}`;
    const have = skipped.get(key);
    if (have) have.count++;
    else skipped.set(key, { rule, reason, count: 1 });
  };
  const done = new Map<string, Patch | undefined>();
  for (const p of problems) {
    const fixer = FIXERS[p.rule];
    if (!fixer) {
      skip(p.rule, NO_FIX);
      continue;
    }
    const { file, line } = p.location ?? {};
    if (!file || !line || !/\.tex$/i.test(file)) {
      skip(p.rule, 'the problem has no line in a .tex file');
      continue;
    }
    const key = `${p.rule}\0${file}\0${line}`;
    if (done.has(key)) {
      const patch = done.get(key);
      if (patch) fixed.push(p);
      else skip(p.rule, 'no change was found');
      continue;
    }
    const src = read(file);
    if (src === undefined) {
      done.set(key, undefined);
      skip(p.rule, 'the file cannot be read');
      continue;
    }
    const result = fixer(src, line);
    if (typeof result === 'string') {
      done.set(key, undefined);
      skip(p.rule, result);
      continue;
    }
    const edits = result.map((r) => ({
      file,
      start: r.start,
      end: r.end,
      old: src.slice(r.start, r.end),
      new: r.text,
    }));
    const patched = applyEdits(src, edits) as string;
    const patch: Patch = { rule: p.rule, file, line, edits, diff: unifiedDiff(file, src, patched) };
    done.set(key, patch);
    patches.push(patch);
    fixed.push(p);
  }
  return { patches, skipped: [...skipped.values()], fixed };
}
