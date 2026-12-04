import type { Problem } from '../types.js';
import { type AuxLabel, parseAuxLabels } from './aux-file.js';
import { inferMainTextEnd } from './main-end.js';
import type { VenueContext, VenueProfile } from './types.js';

const PAPER = {
  a4: { w: 210, h: 297, label: 'A4 (210 × 297 mm)' },
  letter: { w: 215.9, h: 279.4, label: 'US Letter (8.5 × 11 in)' },
} as const;
const TOLERANCE_MM = 3;

/** The end label's entry in the .aux, and its page when that is a number. */
function endLabelPage(
  endLabel: string | undefined,
  ctx: VenueContext,
): { entry?: AuxLabel; page?: number } {
  if (!endLabel || !ctx.aux) return {};
  const entry = parseAuxLabels(ctx.aux).get(endLabel);
  if (!entry) return {};
  return /^\d+$/.test(entry.page) ? { entry, page: Number(entry.page) } : { entry };
}

/**
 * Last page of the main text: the page of the end label, or, when the profile has an
 * end label that the .aux lacks, where the back matter starts (`inferMainTextEnd`).
 */
function mainTextPages(profile: VenueProfile, ctx: VenueContext): number | undefined {
  const endLabel = profile.pageLimit?.endLabel;
  if (!endLabel) return undefined;
  const { page } = endLabelPage(endLabel, ctx);
  if (page !== undefined) return page;
  return ctx.facts ? inferMainTextEnd(ctx)?.page : undefined;
}

const pages = (n: number) => `${n} page${n === 1 ? '' : 's'}`;

/**
 * The page-limit line used in the venue summary: "main text 7 pages, limit 8 (12 in
 * total)", or "12 pages, limit 8" when all pages count.
 */
export function pageLimitText(profile: VenueProfile, ctx: VenueContext): string | undefined {
  const max = profile.pageLimit?.max;
  if (max === undefined) return undefined;
  const total = ctx.facts?.pageCount;
  const main = mainTextPages(profile, ctx);
  if (main !== undefined)
    return `main text ${pages(main)}, limit ${max}${total !== undefined ? ` (${total} in total)` : ''}`;
  return total !== undefined ? `${pages(total)}, limit ${max}` : undefined;
}

/** `page-limit-exceeded` for a main text that ends on `page`. */
function mainTextExceeded(
  page: number,
  max: number,
  ctx: VenueContext,
  end: { detail: string; before: string },
): Problem {
  return {
    rule: 'page-limit-exceeded',
    check: 'venue',
    severity: 'error',
    message: `The main text is ${pages(page)}; the limit is ${max}${ctx.facts?.pageCount !== undefined ? ` (${ctx.facts.pageCount} pages in total)` : ''}`,
    location: { page },
    detail: end.detail,
    fix: `Cut ${page - max === 1 ? 'about a page' : `about ${page - max} pages`} before ${end.before}, or move material to the appendix`,
    data: { pages: page, max },
  };
}

/**
 * The end label is missing (or not on a numbered page) and there is a PDF: count up to
 * the back matter when it can be found, and never count every page against a limit
 * that is only for the main text.
 */
function withoutEndLabel(
  endLabel: string,
  max: number,
  ctx: VenueContext & { facts: NonNullable<VenueContext['facts']> },
  entry: AuxLabel | undefined,
): Problem[] {
  const total = ctx.facts.pageCount;
  const why = entry
    ? `\\label{${endLabel}} is on page "${entry.page}", which is not a page number`
    : `\\label{${endLabel}} not found in the .aux`;
  const missing = (message: string): Problem => ({
    rule: 'page-limit-label-missing',
    check: 'venue',
    severity: 'warning',
    message,
    fix: `Put \`\\label{${endLabel}}\` right after the last line of the main text (before references/appendix) and rebuild`,
    data: { endLabel },
  });
  const end = inferMainTextEnd(ctx);
  if (end) {
    const where = `“${end.heading}” on page ${end.headingPage}`;
    const problems = [missing(`${why}; counted ${pages(end.page)} of main text, up to ${where}`)];
    if (end.page > max)
      problems.push(
        mainTextExceeded(end.page, max, ctx, {
          detail: `No \`\\label{${endLabel}}\` in the .aux, so the main text was taken to end before ${where}. Partial pages count as full pages.`,
          before: where,
        }),
      );
    return problems;
  }
  if (total > max)
    return [
      missing(
        `${why}, and Overfull could not tell where the main text ends (no References or appendix heading); the paper is ${pages(total)} in total, the limit for the main text is ${max}`,
      ),
    ];
  return [missing(`${why}; counted all pages`)];
}

/** Page-limit problems. Counts all pages, or the main text up to the end label. */
export function pageLimitProblems(profile: VenueProfile, ctx: VenueContext): Problem[] {
  const limit = profile.pageLimit;
  if (!limit) return [];
  const { max, endLabel } = limit;
  if (endLabel) {
    const { entry, page } = endLabelPage(endLabel, ctx);
    if (page !== undefined) {
      const end = {
        detail: `Counted up to \`\\label{${endLabel}}\`. Partial pages count as full pages.`,
        before: `\`\\label{${endLabel}}\``,
      };
      return [
        ...(page > max ? [mainTextExceeded(page, max, ctx, end)] : []),
        ...floatsAfterEnd(ctx.aux ?? '', page, endLabel),
      ];
    }
    // Only say pages were counted when there was a PDF to count them in.
    if (ctx.facts) return withoutEndLabel(endLabel, max, { ...ctx, facts: ctx.facts }, entry);
  }
  const total = ctx.facts?.pageCount;
  if (total === undefined) {
    return [
      {
        rule: 'page-limit-unchecked',
        check: 'venue',
        severity: 'info',
        message: `Page limit (${max}) not checked: no PDF`,
        fix: 'Build the PDF first: `overfull build` locally, or an earlier step of your CI workflow',
      },
    ];
  }
  if (total <= max) return [];
  return [
    {
      rule: 'page-limit-exceeded',
      check: 'venue',
      severity: 'error',
      message: `The paper is ${pages(total)}; the limit is ${max} (all pages counted)`,
      fix: `Cut ${total - max} page(s), or set \`venue.pageLimit.endLabel\` if references/appendix do not count`,
      data: { pages: total, max },
    },
  ];
}

const FLOAT_LABEL = /^(fig|figure|tab|table):/i;
const APPENDIX_LABEL = /^(?:app|appendix)\b|^app(?:endix)?[:._-]|[:._-]app(?:endix)?(?:[:._-]|$)/i;

/**
 * Figures and tables of the main text that LaTeX floated past the end label. Appendix
 * floats are skipped: labels named `app…`/`appendix…`, numbered like `A.1`, or on or
 * after the page of the first appendix label.
 */
function floatsAfterEnd(aux: string, endPage: number, endLabel: string): Problem[] {
  const labels = parseAuxLabels(aux);
  const pageOf = (p: string) => (/^\d+$/.test(p) ? Number(p) : undefined);
  let appendixPage = Number.POSITIVE_INFINITY;
  for (const [name, l] of labels) {
    const page = pageOf(l.page);
    if (page !== undefined && !FLOAT_LABEL.test(name) && APPENDIX_LABEL.test(name)) {
      appendixPage = Math.min(appendixPage, page);
    }
  }
  const problems: Problem[] = [];
  for (const [name, l] of labels) {
    if (!FLOAT_LABEL.test(name) || APPENDIX_LABEL.test(name.replace(FLOAT_LABEL, ''))) continue;
    if (/^[A-Z](?:\.|$)/.test(l.ref)) continue;
    const page = pageOf(l.page);
    if (page === undefined || page <= endPage || page >= appendixPage) continue;
    const kind = /^(fig|figure):/i.test(name) ? 'Figure' : 'Table';
    problems.push({
      rule: 'float-after-main-end',
      check: 'venue',
      severity: 'warning',
      message: `${kind} ${name} floated to page ${page}, after the end of the main text (page ${endPage}); it may not count toward the page limit but reviewers will see it outside the main text`,
      location: { page },
      fix: `Place the ${kind.toLowerCase()} earlier (\`[t]\` or \`[htbp]\`, or move it closer to where it is first referenced) so it lands before \`\\label{${endLabel}}\`, or move it to the appendix on purpose`,
      data: { label: name, page, endPage, endLabel },
    });
  }
  return problems;
}

/** Paper-size mismatch (warning), checked on every page; reports the first offender. */
export function paperSizeProblems(profile: VenueProfile, ctx: VenueContext): Problem[] {
  const want = profile.paper;
  if (!want || want === 'any' || !ctx.facts) return [];
  const target = PAPER[want];
  const off = ctx.facts.pages.filter(
    (p) =>
      Math.abs(p.widthMm - target.w) > TOLERANCE_MM ||
      Math.abs(p.heightMm - target.h) > TOLERANCE_MM,
  );
  const first = off[0];
  if (!first) return [];
  const other = want === 'a4' ? 'letter' : 'a4';
  const isOther =
    Math.abs(first.widthMm - PAPER[other].w) <= TOLERANCE_MM &&
    Math.abs(first.heightMm - PAPER[other].h) <= TOLERANCE_MM;
  const size = isOther ? PAPER[other].label : `${first.widthMm} × ${first.heightMm} mm`;
  return [
    {
      rule: 'paper-size-mismatch',
      check: 'venue',
      severity: 'warning',
      message: `Page ${first.number} is ${size}, venue expects ${target.label}${off.length > 1 ? ` (${off.length} pages differ)` : ''}`,
      location: { page: first.number },
      fix:
        want === 'a4'
          ? 'Use `\\documentclass[a4paper]{...}` or `\\usepackage[a4paper]{geometry}`'
          : 'Use `\\documentclass[letterpaper]{...}` or `\\usepackage[letterpaper]{geometry}`',
      data: { expected: want, widthMm: first.widthMm, heightMm: first.heightMm, pages: off.length },
    },
  ];
}
