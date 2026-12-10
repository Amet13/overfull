import type {
  PdfFacts,
  PdfFigure,
  PdfInfo,
  PdfjsLike,
  PdfjsMetadata,
  PdfjsStructNode,
  PdfPage,
  PdfTextItem,
  PdfXmp,
} from './types.js';

const PT_TO_MM = 25.4 / 72;

/** Reads a key from a pdf.js result that may be a `Map` or a plain object. */
function pick(source: unknown, key: string): unknown {
  if (source instanceof Map) return source.get(key);
  if (source && typeof source === 'object') return (source as Record<string, unknown>)[key];
  return undefined;
}

function str(v: unknown): string | undefined {
  if (typeof v !== 'string') return undefined;
  const t = v.trim();
  return t ? t : undefined;
}

/** pdf.js concatenates rdf:Alt entries; collapse an exact repetition ("TT" → "T"). */
function dedupeRepeat(s: string | undefined): string | undefined {
  if (!s) return s;
  for (let parts = 2; parts <= 4; parts++) {
    if (s.length % parts !== 0) continue;
    const unit = s.slice(0, s.length / parts);
    if (unit.repeat(parts) === s) return unit;
  }
  return s;
}

function readInfo(info: object): PdfInfo {
  const out: PdfInfo = {};
  const map: [keyof PdfInfo, string][] = [
    ['title', 'Title'],
    ['author', 'Author'],
    ['subject', 'Subject'],
    ['keywords', 'Keywords'],
    ['creator', 'Creator'],
    ['producer', 'Producer'],
    ['pdfVersion', 'PDFFormatVersion'],
  ];
  for (const [k, src] of map) {
    const v = str(pick(info, src));
    if (v) out[k] = v;
  }
  return out;
}

function readXmp(md: PdfjsMetadata | null): PdfXmp {
  if (!md) return {};
  const out: PdfXmp = {};
  const title = dedupeRepeat(str(md.get('dc:title')));
  if (title) out.title = title;
  const lang = md.get('dc:language');
  const langStr = Array.isArray(lang) ? str(lang[0]) : str(lang);
  if (langStr) out.language = langStr;
  const creators = md.get('dc:creator');
  if (Array.isArray(creators)) {
    const list = creators.filter((c): c is string => typeof c === 'string' && c.trim() !== '');
    if (list.length) out.creators = list;
  }
  const part = Number.parseInt(String(md.get('pdfuaid:part') ?? ''), 10);
  if (Number.isFinite(part)) out.pdfuaPart = part;
  return out;
}

function pageText(items: unknown[]): string {
  let text = '';
  for (const item of items) {
    const s = pick(item, 'str');
    if (typeof s !== 'string') continue;
    text += s;
    if (pick(item, 'hasEOL') === true) text += '\n';
  }
  return text;
}

interface Placed {
  s: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Items closer than this (points) on one baseline are one line; a column gap is wider. */
const WORD_GAP_PT = 6;

/**
 * The line an item is on: the items on its baseline that touch it in a chain, so a
 * two-column page gives one column's line. Text and rectangle in PDF points.
 */
function lineAround(all: Placed[], at: Placed): PdfTextItem {
  const row = all.filter((p) => Math.abs(p.y - at.y) <= 1).sort((a, b) => a.x - b.x);
  // The gap between item k and the next one on the row, in points.
  const gap = (k: number) => {
    const a = row[k] as Placed;
    const b = row[k + 1] as Placed;
    return b.x - (a.x + a.w);
  };
  let i = row.indexOf(at);
  let j = i;
  while (i > 0 && gap(i - 1) < WORD_GAP_PT) i--;
  while (j < row.length - 1 && gap(j) < WORD_GAP_PT) j++;
  const run = row.slice(i, j + 1);
  let text = '';
  run.forEach((p, k) => {
    const prev = run[k - 1];
    const space = prev ? p.x - (prev.x + prev.w) : 0;
    text += (prev && space > 0.5 && !/\s$/.test(text) && !/^\s/.test(p.s) ? ' ' : '') + p.s;
  });
  const first = run[0] as Placed;
  const last = run[run.length - 1] as Placed;
  const top = Math.max(...run.map((p) => p.y + p.h));
  return { text: text.replace(/\s+/g, ' ').trim(), rect: [first.x, at.y, last.x + last.w, top] };
}

/**
 * Text extent in mm from the left and top edges of the page box (unrotated pages only),
 * and the line at each edge.
 */
function textBoxOf(
  items: unknown[],
  view: number[],
): Pick<PdfPage, 'textBox' | 'textEdges'> | undefined {
  const [x0 = 0, , , y1 = 0] = view;
  const placed: Placed[] = [];
  const counted: Placed[] = [];
  for (const item of items) {
    const s = pick(item, 'str');
    const t = pick(item, 'transform');
    const width = pick(item, 'width');
    if (typeof s !== 'string' || !Array.isArray(t) || typeof width !== 'number') continue;
    const [, , , d = 0, e = 0, f = 0] = t as number[];
    const height = Math.abs(
      typeof pick(item, 'height') === 'number' ? (pick(item, 'height') as number) : d,
    );
    if (![e, f, width, height].every(Number.isFinite) || width <= 0) continue;
    const p = { s, x: e, y: f, w: width, h: height };
    placed.push(p);
    if (!s.trim()) continue;
    // Line numbers of review versions (lineno, the CVPR ruler) sit in the margin on purpose.
    if (/^\s*\d{1,5}\s*$/.test(s)) continue;
    counted.push(p);
  }
  if (!counted.length) return undefined;
  let left = counted[0] as Placed;
  let right = left;
  let top = left;
  let bottom = left;
  for (const p of counted) {
    if (p.x < left.x) left = p;
    if (p.x + p.w > right.x + right.w) right = p;
    if (p.y + p.h > top.y + top.h) top = p;
    if (p.y < bottom.y) bottom = p;
  }
  const mm = (v: number) => Math.round(v * PT_TO_MM * 10) / 10;
  return {
    textBox: {
      leftMm: mm(left.x - x0),
      rightMm: mm(right.x - x0 + right.w),
      topMm: mm(y1 - (top.y + top.h)),
      bottomMm: mm(y1 - bottom.y),
    },
    textEdges: {
      left: lineAround(placed, left),
      right: lineAround(placed, right),
      top: lineAround(placed, top),
      bottom: lineAround(placed, bottom),
    },
  };
}

/** Text items below this size are recorded for `figure-text-too-small`. */
const SMALL_TEXT_PT = 7;
const SMALL_TEXT_PER_PAGE = 20;

/** Items set in a font size below 7 pt (words of two or more characters), smallest first. */
function smallTextOf(items: unknown[]): PdfPage['smallText'] {
  const out: { sizePt: number; text: string }[] = [];
  for (const item of items) {
    const s = pick(item, 'str');
    const t = pick(item, 'transform');
    if (typeof s !== 'string' || !Array.isArray(t)) continue;
    const text = s.trim();
    if (text.length < 2) continue;
    const [a = 0, b = 0, c = 0, d = 0] = t as number[];
    const size = Math.max(Math.hypot(a, b), Math.hypot(c, d));
    if (!Number.isFinite(size) || size <= 0.5 || size >= SMALL_TEXT_PT) continue;
    out.push({ sizePt: Math.round(size * 10) / 10, text: text.slice(0, 40) });
  }
  if (!out.length) return undefined;
  return out.sort((x, y) => x.sizePt - y.sizePt).slice(0, SMALL_TEXT_PER_PAGE);
}

function collectFigures(node: unknown, page: number, out: PdfFigure[]): void {
  if (!node || typeof node !== 'object') return;
  const n = node as PdfjsStructNode;
  if (n.role === 'Figure') {
    const alt = str(n.alt);
    out.push(alt ? { page, alt } : { page });
  }
  if (Array.isArray(n.children)) for (const c of n.children) collectFigures(c, page, out);
}

/**
 * Extracts the facts Overfull checks from a PDF using an injected pdf.js.
 * The input buffer is copied, because pdf.js transfers (detaches) it.
 */
export async function extractPdfFacts(data: Uint8Array, pdfjs: PdfjsLike): Promise<PdfFacts> {
  const task = pdfjs.getDocument({
    data: data.slice(),
    isEvalSupported: false,
    useSystemFonts: false,
    disableFontFace: true,
    verbosity: 0,
  });
  const doc = await task.promise;
  try {
    const { info, metadata } = await doc.getMetadata();
    const pdfInfo = readInfo(info);
    const xmp = readXmp(metadata);
    const markInfo = await doc.getMarkInfo().catch(() => null);
    const prefs = doc.getViewerPreferences
      ? await doc.getViewerPreferences().catch(() => null)
      : undefined;
    const pages: PdfPage[] = [];
    const figures: PdfFigure[] = [];
    let hasStructTree = false;
    for (let i = 1; i <= doc.numPages; i++) {
      const page = await doc.getPage(i);
      const [x0 = 0, y0 = 0, x1 = 0, y1 = 0] = page.view;
      let w = Math.abs(x1 - x0) * PT_TO_MM;
      let h = Math.abs(y1 - y0) * PT_TO_MM;
      if ((page.rotate ?? 0) % 180 !== 0) [w, h] = [h, w];
      const content = await page.getTextContent();
      const box = (page.rotate ?? 0) % 360 === 0 ? textBoxOf(content.items, page.view) : undefined;
      const small = smallTextOf(content.items);
      pages.push({
        number: i,
        text: pageText(content.items),
        widthMm: Math.round(w * 10) / 10,
        heightMm: Math.round(h * 10) / 10,
        ...(box ?? {}),
        ...(small ? { smallText: small } : {}),
      });
      const tree = await page.getStructTree().catch(() => null);
      if (tree) {
        hasStructTree = true;
        collectFigures(tree, i, figures);
      }
      page.cleanup?.();
    }
    const language = str(pick(info, 'Language')) ?? xmp.language;
    const title = pdfInfo.title ?? xmp.title;
    const display = pick(prefs, 'DisplayDocTitle');
    const facts: PdfFacts = {
      pageCount: doc.numPages,
      pages,
      info: pdfInfo,
      xmp,
      tagged: pick(markInfo, 'Marked') === true,
      hasStructTree,
      figures,
    };
    if (language) facts.language = language;
    if (title) facts.title = title;
    if (typeof display === 'boolean') facts.displayDocTitle = display;
    else if (prefs === null) facts.displayDocTitle = false;
    if (xmp.pdfuaPart !== undefined) facts.pdfua = xmp.pdfuaPart;
    return facts;
  } finally {
    await (task.destroy ? task.destroy() : doc.destroy?.());
  }
}
