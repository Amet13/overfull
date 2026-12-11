import type { Problem, RuleInfo } from '../types.js';
import type { FigureSettings } from '../venue/types.js';
import { smallTextProblems } from './small-text.js';
import { type3FontProblems } from './type3.js';
import type { PdfFacts, PdfImage } from './types.js';

export const imageRules: RuleInfo[] = [
  {
    id: 'low-resolution-image',
    check: 'output',
    severity: 'warning',
    title: 'Raster figure at low resolution',
    summary:
      'A raster image in the PDF prints at fewer than 150 pixels per inch (its effective resolution on the page). Camera-ready portals and print proofs show it blurry, and some ask for 300 dpi. Screenshots and plots saved as small PNG or JPEG files and scaled up to the column width are the usual cause.',
    fix: 'Export the figure again at a higher resolution (for matplotlib, `fig.savefig("fig.pdf")` keeps plots as vectors; for a bitmap use `dpi=300`), or include a vector PDF. Check with `pdfimages -list main.pdf`, where `x-ppi` and `y-ppi` are the effective resolution.',
  },
];

/**
 * Parses `pdfimages -list` output (poppler): one row per image with the page,
 * kind, pixel size and effective resolution. Rows that do not parse are skipped.
 */
export function parsePdfimages(text: string): PdfImage[] {
  const lines = text.split(/\r?\n/);
  const sepIndex = lines.findIndex((l) => /^-{4,}(\s+-+)*\s*$/.test(l));
  if (sepIndex < 0) return [];
  const images: PdfImage[] = [];
  for (const line of lines.slice(sepIndex + 1)) {
    const t = line.trim().split(/\s+/);
    // page num type width height color comp bpc enc interp object ID x-ppi y-ppi size ratio
    if (t.length < 16) continue;
    const page = Number(t[0]);
    const width = Number(t[3]);
    const height = Number(t[4]);
    const xPpi = Number(t[12]);
    const yPpi = Number(t[13]);
    if (![page, width, height, xPpi, yPpi].every(Number.isFinite)) continue;
    images.push({ page, kind: t[2] ?? '', width, height, xPpi, yPpi });
  }
  return images;
}

export interface ImageOptions {
  /** Effective resolution below which an image is reported. Default 150. */
  minDpi?: number;
  /** Text size in points below which text is reported (`figure-text-too-small`). Default 5. */
  minTextPt?: number;
  /** `error` makes `low-resolution-image` and `figure-text-too-small` errors; `off` drops them. Default `warn`. */
  severity?: 'warn' | 'error' | 'off';
}

/** Thresholds and severity from a profile's `figures` setting (venue YAML or `venue.figures`). */
export function figureOptions(profile?: { figures?: FigureSettings }): ImageOptions {
  const f = profile?.figures;
  const o: ImageOptions = {};
  if (f?.minDpi !== undefined) o.minDpi = f.minDpi;
  if (f?.minTextPt !== undefined) o.minTextPt = f.minTextPt;
  if (f?.severity !== undefined) o.severity = f.severity;
  return o;
}

/** Images with fewer pixels than this (icons, rules, logos) are not worth reporting. */
const MIN_PIXELS = 10_000;

/**
 * One `low-resolution-image` problem when raster figures print below `minDpi`.
 * Silent when the images were not measured. Masks and soft masks inherit their
 * parent's size and are ignored.
 */
export function lowResolutionImageProblems(facts: PdfFacts, opts: ImageOptions = {}): Problem[] {
  const minDpi = opts.minDpi ?? 150;
  const low = (facts.images ?? [])
    .filter((i) => i.kind === 'image' && i.width * i.height >= MIN_PIXELS)
    .map((i) => ({ ...i, dpi: Math.min(i.xPpi, i.yPpi) }))
    .filter((i) => i.dpi < minDpi);
  if (low.length === 0) return [];
  low.sort((a, b) => a.dpi - b.dpi || a.page - b.page);
  const worst = low[0] as (typeof low)[number];
  const pages = [...new Set(low.map((i) => i.page))].sort((a, b) => a - b);
  const shownPages = pages.slice(0, 8).join(', ') + (pages.length > 8 ? ', …' : '');
  const count = low.length === 1 ? '1 image' : `${low.length} images`;
  return [
    {
      rule: 'low-resolution-image',
      check: 'output',
      severity: 'warning',
      location: { page: worst.page },
      message: `${count} below ${minDpi} dpi (lowest: ${Math.round(worst.dpi)} dpi, ${worst.width}×${worst.height} px, page ${worst.page})`,
      detail: `Pages ${shownPages}. Raster figures at this resolution print blurry; camera-ready portals often ask for 300 dpi.`,
      fix: 'Re-export the figure at a higher resolution or as a vector PDF (matplotlib: `savefig("fig.pdf")`, or `dpi=300` for a bitmap). Check with `pdfimages -list main.pdf`.',
      data: { minDpi, pages, lowestDpi: Math.round(worst.dpi) },
    },
  ];
}

/** Problems from the tools run beside pdf.js (`pdffonts`, `pdfimages`): Type 3 fonts, low-resolution images and tiny text. */
export function measuredPdfProblems(facts: PdfFacts, opts: ImageOptions = {}): Problem[] {
  const mode = opts.severity ?? 'warn';
  const figures = [
    ...lowResolutionImageProblems(facts, opts),
    ...smallTextProblems(facts, opts.minTextPt),
  ];
  return [
    ...type3FontProblems(facts),
    ...(mode === 'off'
      ? []
      : figures.map((p) => (mode === 'error' ? { ...p, severity: 'error' as const } : p))),
  ];
}
