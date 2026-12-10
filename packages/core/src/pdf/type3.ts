import type { Problem, RuleInfo } from '../types.js';
import type { PdfFacts } from './types.js';

export const type3Rules: RuleInfo[] = [
  {
    id: 'type3-font',
    check: 'output',
    severity: 'warning',
    title: 'Type 3 font in the PDF',
    summary:
      'The PDF contains a Type 3 (bitmap or procedural) font. Camera-ready portals such as IEEE PDF eXpress and several ML venues reject or warn about Type 3 fonts, and they render poorly on screen. They almost always come from figures: matplotlib, dvips or old EPS exports.',
    fix: 'In matplotlib set `plt.rcParams["pdf.fonttype"] = 42` (and `"ps.fonttype"`) and re-export the figure; for other tools export PDF with fonts embedded as TrueType/Type 1 or convert text to outlines. Rebuild and run `pdffonts main.pdf` to confirm no `Type 3` remains.',
  },
];

/**
 * One `type3-font` problem when `pdffonts` (facts.fonts) lists Type 3 fonts.
 * Silent when the fonts were not measured.
 */
export function type3FontProblems(facts: PdfFacts): Problem[] {
  const t3 = (facts.fonts ?? []).filter((f) => /^type\s*3$/i.test(f.type));
  if (t3.length === 0) return [];
  const names = [...new Set(t3.map((f) => f.name || '(unnamed)'))];
  const shown = names.slice(0, 5).join(', ') + (names.length > 5 ? ', …' : '');
  return [
    {
      rule: 'type3-font',
      check: 'output',
      severity: 'warning',
      message: `${names.length === 1 ? '1 Type 3 font' : `${names.length} Type 3 fonts`}: ${shown}`,
      detail:
        'Type 3 fonts usually come from figures exported by matplotlib (default), dvips or old EPS tools. Portals such as IEEE PDF eXpress and ACM reject or warn about them.',
      fix: 'In matplotlib: `plt.rcParams["pdf.fonttype"] = 42`, then re-export the figure. Otherwise export with fonts embedded or as outlines. Check with `pdffonts main.pdf`.',
      data: { fonts: names },
    },
  ];
}
