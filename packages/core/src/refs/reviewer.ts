/**
 * reviewer-flagged-reference: a reviewer's note that proofback placed on a citation
 * whose reference overfull could not confirm. The two tools meet here: proofback says
 * where a reviewer looked, overfull says which references are doubtful, and the
 * author sees both on one line.
 *
 * The rule never prints reviewer text or names: only the key, the file and the line
 * (the same promise as review-records-in-source). Browser-safe: callers pass the text
 * of the `.proofback/rounds/*.json` files.
 */
import type { BibEntry } from '../bib/parse.js';
import type { Problem } from '../types.js';
import { citeLocations } from '../venue/tex.js';
import type { TexFile } from '../venue/types.js';
import type { RefResult } from './types.js';

/** The most lines of one note's range that are searched for `\cite`. */
const MAX_RANGE_LINES = 20;
/** The most items read from one round file. */
const MAX_ITEMS = 5000;
const OPEN = new Set(['open', 'discuss']);
/** Statuses the author has not settled: a reference in one of these is doubtful. */
const DOUBTFUL = new Set<RefResult['status']>(['mismatch', 'not-found', 'unverifiable']);

interface Flag {
  file: string;
  line: number;
  endLine: number;
}

/** The place of each open item in a round file; unreadable text gives none. */
export function openItemPlaces(text: string): Flag[] {
  let doc: unknown;
  try {
    doc = JSON.parse(text);
  } catch {
    return [];
  }
  const items = (doc as { items?: unknown } | null)?.items;
  if (!Array.isArray(items)) return [];
  const out: Flag[] = [];
  for (const it of items.slice(0, MAX_ITEMS)) {
    const i = it as {
      status?: unknown;
      target?: { file?: unknown; line?: unknown; end_line?: unknown };
    };
    const t = i?.target;
    const status = i?.status ?? 'open';
    if (typeof status !== 'string' || !OPEN.has(status) || !t) continue;
    if (typeof t.file !== 'string' || !Number.isInteger(t.line) || (t.line as number) < 1) continue;
    const line = t.line as number;
    const end = Number.isInteger(t.end_line) ? Math.max(line, t.end_line as number) : line;
    out.push({ file: t.file, line, endLine: Math.min(end, line + MAX_RANGE_LINES - 1) });
  }
  return out;
}

/** Keys cited in lines `flag.line..flag.endLine` of a `.tex` file, or the entry on a `.bib` line. */
function keysAt(flag: Flag, texFiles: TexFile[], entries: BibEntry[]): string[] {
  if (/\.bib$/i.test(flag.file)) {
    return entries
      .filter((e) => e.file === flag.file && e.line !== undefined)
      .filter((e) => (e.line as number) >= flag.line && (e.line as number) <= flag.endLine)
      .map((e) => e.key);
  }
  const file = texFiles.find((f) => f.path === flag.file);
  if (!file) return [];
  const lines = file.content.split('\n').slice(flag.line - 1, flag.endLine);
  return [...citeLocations([{ path: file.path, content: lines.join('\n') }]).keys()];
}

const WHAT: Record<string, string> = {
  mismatch: 'differs from its record',
  'not-found': 'was not found in any index',
  unverifiable: 'could not be verified',
};

/**
 * One warning per (note, key) where the key's reference is mismatched, not found or
 * unverifiable. `results` are the outcomes of `verifyEntries`; offline ones are skipped,
 * because the network not answering says nothing about the reference.
 */
export function reviewerFlaggedProblems(
  rounds: { path: string; text: string }[],
  texFiles: TexFile[],
  entries: BibEntry[],
  results: RefResult[],
): Problem[] {
  const byKey = new Map(results.map((r) => [r.key, r]));
  const seen = new Set<string>();
  const out: Problem[] = [];
  for (const round of rounds) {
    for (const flag of openItemPlaces(round.text)) {
      for (const key of keysAt(flag, texFiles, entries)) {
        const r = byKey.get(key);
        const id = `${flag.file}:${flag.line}:${key}`;
        if (!r || !DOUBTFUL.has(r.status) || r.reason === 'offline' || seen.has(id)) continue;
        seen.add(id);
        out.push({
          rule: 'reviewer-flagged-reference',
          check: 'references',
          severity: 'warning',
          message: `A reviewer note is open on \`${key}\`, and the reference ${WHAT[r.status]}`,
          location: { file: flag.file, line: flag.line },
          detail:
            'proofback placed an open reviewer note on this line. Overfull never prints reviewer text; read the note with `proofback show`.',
          fix: 'Check the entry against the publisher page and fix it with `overfull cite <doi>`, then mark the note done with `proofback resolve`.',
          data: { key, status: r.status },
        });
      }
    }
  }
  return out;
}
