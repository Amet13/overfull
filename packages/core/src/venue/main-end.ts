import type { PdfPage } from '../pdf/types.js';
import { readGroup } from './tex.js';
import type { VenueContext } from './types.js';

/** Where the main text ends, found without `\label{overfull:main-end}`. */
export interface MainTextEnd {
  /** Last page of the main text (partial pages count as full pages). */
  page: number;
  /** The heading that follows the main text, as printed. */
  heading: string;
  /** The page that heading is on. */
  headingPage: number;
}

const BACK_MATTER_WORD =
  'References|REFERENCES|Bibliography|BIBLIOGRAPHY|Literature Cited|LITERATURE CITED|Appendices|APPENDICES|Appendix(?: [A-Z](?:[.:] .+)?)?|APPENDIX(?: [A-Z])?';

/**
 * A line of PDF text that is a back-matter heading: alone on its line, optionally
 * numbered (`7 References`, `A. Appendix`), with review line numbers around it.
 */
const BACK_MATTER_LINE = new RegExp(
  `^(?:\\d{1,4}\\s+)*(?:(?:\\d+(?:\\.\\d+)*|[A-Z])\\.?\\s+)?(${BACK_MATTER_WORD})(?:\\s+\\d{1,4})*$`,
);
const BACK_MATTER_TITLE = /^(?:References|Bibliography|Literature Cited|Appendix|Appendices)\b/i;
/** Longest table-of-contents line read. */
const MAX_TOC_LINE = 2000;
const PAGE_NUMBER = /^(?:\d{1,4}|[ivxlcdm]{1,8})$/i;

/**
 * Finds where the main text ends: the first References, Bibliography or appendix
 * heading, from the PDF text or the .aux table of contents. When the heading opens its
 * page, the main text ends on the page before; otherwise on the heading's page.
 * Undefined when there is no such heading.
 */
export function inferMainTextEnd(ctx: VenueContext): MainTextEnd | undefined {
  const pages = ctx.facts?.pages ?? [];
  const running = runningLines(pages);
  const candidates = [
    ...fromPdfText(pages, running),
    ...fromToc(ctx.aux ?? '', pages, running),
  ].filter((c) => c.page >= 1);
  return candidates.sort((a, b) => a.page - b.page)[0];
}

/** Lines of a page without running heads and page or line numbers. */
function contentLines(page: PdfPage | undefined, running: Set<string>): string[] {
  if (!page) return [];
  return page.text
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l !== '' && !running.has(l) && !PAGE_NUMBER.test(l));
}

/** Lines at the top of at least half of the pages (from three on): running heads. */
function runningLines(pages: PdfPage[]): Set<string> {
  const withText = pages.filter((p) => p.text.trim() !== '');
  if (withText.length < 3) return new Set();
  const counts = new Map<string, number>();
  for (const p of withText) {
    const top = new Set(contentLines(p, new Set()).slice(0, 2));
    for (const l of top) counts.set(l, (counts.get(l) ?? 0) + 1);
  }
  return new Set([...counts].filter(([, n]) => n * 2 >= withText.length).map(([l]) => l));
}

function fromPdfText(pages: PdfPage[], running: Set<string>): MainTextEnd[] {
  for (const p of pages) {
    if (p.number < 2) continue;
    const lines = contentLines(p, running);
    const at = lines.findIndex((l) => BACK_MATTER_LINE.test(l));
    if (at < 0) continue;
    const heading = BACK_MATTER_LINE.exec(lines[at] as string)?.[1] as string;
    return [{ page: at === 0 ? p.number - 1 : p.number, heading, headingPage: p.number }];
  }
  return [];
}

/**
 * Sections and chapters in the .aux table of contents that start the back matter:
 * References or Bibliography (biblatex `bibintoc`, `\addcontentsline`), or the first
 * appendix (numbered with a capital letter after `\appendix`).
 */
function fromToc(aux: string, pages: PdfPage[], running: Set<string>): MainTextEnd[] {
  const re = /\\@writefile\{toc\}\{\\contentsline\s*\{(?:part|chapter|section)\}/g;
  for (let m = re.exec(aux); m; m = re.exec(aux)) {
    // One toc line is short: read its groups from a bounded slice, so an unclosed
    // brace in a crafted .aux cannot make every match scan to the end of the file.
    const line = aux.slice(m.index + m[0].length, m.index + m[0].length + MAX_TOC_LINE);
    let i = 0;
    while (line[i] === ' ') i++;
    const title = readGroup(line, i);
    if (!title) continue;
    i = title.end;
    while (line[i] === ' ') i++;
    const page = readGroup(line, i);
    if (!page || !/^\d+$/.test(page.value.trim())) continue;
    const number = /\\numberline\s*\{([^}]*)\}/.exec(title.value)?.[1]?.trim() ?? '';
    const heading = plainTitle(title.value);
    if (!BACK_MATTER_TITLE.test(heading) && !/^[A-Z]$/.test(number)) continue;
    const headingPage = Number(page.value.trim());
    const first = contentLines(pages[headingPage - 1], running)[0];
    // Without the PDF text there is no telling whether the heading opens the page:
    // assume it does, so an unclear case is never an error.
    const opens = first === undefined || first.toLowerCase().includes(heading.toLowerCase());
    return [{ page: opens ? headingPage - 1 : headingPage, heading, headingPage }];
  }
  return [];
}

/** A toc title as printed, without `\numberline{…}`, macros or braces. */
function plainTitle(tex: string): string {
  return tex
    .replace(/\\numberline\s*\{[^}]*\}/g, '')
    .replace(/\\[a-zA-Z@]+\*?\s*/g, '')
    .replace(/[{}]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}
