import type { Problem, RuleInfo } from '../types.js';
import type { PdfFacts } from './types.js';

export const smallTextRules: RuleInfo[] = [
  {
    id: 'figure-text-too-small',
    check: 'output',
    severity: 'warning',
    title: 'Text in a figure is too small to read',
    summary:
      'Several text items in the PDF are set below 5 pt (axis labels, legends, tick labels). That is unreadable in print and on a laptop at normal zoom, and reviewers notice it. It usually means a wide figure was drawn at full size and then scaled down to the column width.',
    fix: 'Draw the figure at its final size (for matplotlib, `figsize` near the column width, about 3.3 in for one column) and set font sizes of 7 pt or more, or enlarge the labels. Check the smallest size with `pdffonts` and a zoomed look at the page.',
  },
];

/** Fewer small items than this are footnote marks and script levels, not a figure problem. */
const MIN_ITEMS = 3;

/**
 * One `figure-text-too-small` problem when at least three text items are set below `minPt`
 * (default 5 pt). Silent when the page text was not measured.
 */
export function smallTextProblems(facts: PdfFacts, minPt = 5): Problem[] {
  const hits = facts.pages.flatMap((p) =>
    (p.smallText ?? []).filter((t) => t.sizePt < minPt).map((t) => ({ ...t, page: p.number })),
  );
  if (hits.length < MIN_ITEMS) return [];
  hits.sort((a, b) => a.sizePt - b.sizePt || a.page - b.page);
  const worst = hits[0] as (typeof hits)[number];
  const pages = [...new Set(hits.map((h) => h.page))].sort((a, b) => a - b);
  const shownPages = pages.slice(0, 8).join(', ') + (pages.length > 8 ? ', …' : '');
  return [
    {
      rule: 'figure-text-too-small',
      check: 'output',
      severity: 'warning',
      location: { page: worst.page },
      message: `${hits.length} text items below ${minPt} pt (smallest: ${worst.sizePt} pt, "${worst.text}", page ${worst.page})`,
      detail: `Pages ${shownPages}. Text this small is unreadable at print size; it is usually a figure scaled down to fit the column.`,
      fix: 'Draw the figure at its final size and use font sizes of 7 pt or more (matplotlib: `figsize` near the column width, `font.size` 7-8).',
      data: { minPt, pages, smallestPt: worst.sizePt },
    },
  ];
}
