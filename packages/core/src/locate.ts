/**
 * Source locations for PDF findings. A finding from the build log has a file and a
 * line; one from the PDF has only a page. A locator maps a place in the PDF (page,
 * rectangle, text) to the LaTeX source, for example proofback's `locate`, which
 * uses SyncTeX and a TeX-aware aligner. The core does not import a locator: the CLI
 * (and later the browser page) injects one, as they inject pdf.js.
 *
 * The query and result shapes are proofback's locate-v1
 * (https://amet13.github.io/proofback/schema/locate-v1.json); the result fields are
 * the Interop v1 location object plus `confidence` and `reason`.
 */
import type { Problem, Report } from './types.js';

export interface LocateQuery {
  /** 1-based page. */
  page: number;
  /** `[x0, y0, x1, y1]` in PDF points, origin at the bottom left. */
  rect?: [number, number, number, number];
  /** The text at that position. */
  text?: string;
}

export interface LocateResult {
  file?: string;
  line?: number;
  column?: number;
  end_line?: number;
  end_column?: number;
  confidence: 'exact' | 'line' | 'region' | 'page';
  reason: string;
}

/** Answers locate queries, one result per query, in order. */
export interface Locator {
  locate(queries: LocateQuery[]): LocateResult[] | Promise<LocateResult[]>;
}

/** Problems with a page and no source file: the ones a locator can place. */
export function pageOnlyProblems(report: Report): Problem[] {
  return report.checks.flatMap((c) =>
    c.problems.filter((p) => p.location?.page !== undefined && !p.location.file),
  );
}

/** The longest run of words in a snippet, without the `…` that marks a cut. */
function queryText(evidence: string | undefined): string | undefined {
  if (!evidence) return undefined;
  const text = evidence.replace(/^…|…$/g, '').replace(/\s+/g, ' ').trim();
  return text.length >= 3 ? text.slice(0, 200) : undefined;
}

function rectOf(p: Problem): LocateQuery['rect'] | undefined {
  const r = p.data?.rect;
  return Array.isArray(r) && r.length === 4 && r.every((n) => typeof n === 'number')
    ? (r as [number, number, number, number])
    : undefined;
}

/**
 * The query for a page-only problem: its page, its rectangle when the check measured
 * one (`data.rect`, PDF points), and the text the PDF shows there (`data.locate`, else
 * `evidence`).
 * Undefined when the problem has neither: a page alone says nothing about the source.
 */
export function locateQuery(p: Problem): LocateQuery | undefined {
  const page = p.location?.page;
  if (page === undefined) return undefined;
  const rect = rectOf(p);
  const text = queryText(typeof p.data?.locate === 'string' ? p.data.locate : p.evidence);
  if (!rect && !text) return undefined;
  return { page, ...(rect ? { rect } : {}), ...(text ? { text } : {}) };
}

/**
 * Adds `file` and `line` to each page-only problem the locator places with
 * confidence `exact` or `line` (with `exact` also the columns). `page` stays; a
 * `file` set by another rule is never replaced. Returns how many problems got a
 * location.
 */
export async function locateProblems(report: Report, locator: Locator): Promise<number> {
  const asked: { problem: Problem; query: LocateQuery }[] = [];
  for (const problem of pageOnlyProblems(report)) {
    const query = locateQuery(problem);
    if (query) asked.push({ problem, query });
  }
  if (!asked.length) return 0;
  const results = await locator.locate(asked.map((a) => a.query));
  let placed = 0;
  asked.forEach(({ problem }, i) => {
    const r = results[i];
    const loc = problem.location;
    if (!r || !loc || loc.file || !r.file || !r.line) return;
    if (r.confidence !== 'exact' && r.confidence !== 'line') return;
    loc.file = r.file;
    loc.line = r.line;
    if (r.confidence === 'exact') {
      if (r.column) loc.column = r.column;
      if (r.end_line) loc.end_line = r.end_line;
      if (r.end_line && r.end_column) loc.end_column = r.end_column;
    }
    placed++;
  });
  return placed;
}
