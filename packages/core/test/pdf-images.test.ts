import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  figureOptions,
  getRule,
  lowResolutionImageProblems,
  measuredPdfProblems,
  type PdfFacts,
  parsePdfimages,
} from '../src/index.js';

const HEADER = `page   num  type   width height color comp bpc  enc interp  object ID x-ppi y-ppi size ratio
--------------------------------------------------------------------------------------------
`;
const SAMPLE = `${HEADER}   1     0 image    1600  1200  rgb     3   8  jpeg   no        10  0   300   300  210K 3.7%
   2     1 image     400   300  rgb     3   8  image  no        12  0    72    72   92K 26%
   2     2 smask     400   300  gray    1   8  image  no        12  0    72    72   11K 9.1%
   5     3 image     640   480  rgb     3   8  image  no        15  0   110   108  300K 33%
   5     4 image      32    32  rgb     3   8  image  no        16  0    40    40    1K 33%
   7     5 image     800   600  gray    1   8  image  no        18  0   149   149  120K 25%
`;

const base: PdfFacts = {
  pageCount: 8,
  pages: [],
  info: {},
  xmp: {},
  tagged: false,
  hasStructTree: false,
  figures: [],
};

const GOLDEN = fileURLToPath(new URL('../../../tests/golden/pdf/images.json', import.meta.url));

describe('parsePdfimages', () => {
  it('reads kind, size and effective resolution', () => {
    const images = parsePdfimages(SAMPLE);
    expect(images).toHaveLength(6);
    expect(images[3]).toEqual({
      page: 5,
      kind: 'image',
      width: 640,
      height: 480,
      xPpi: 110,
      yPpi: 108,
    });
  });
  it('returns nothing without a table', () => {
    expect(parsePdfimages('')).toEqual([]);
    expect(parsePdfimages("Syntax Error: Couldn't read xref table")).toEqual([]);
  });
});

describe('lowResolutionImageProblems', () => {
  it('is silent when images were not measured', () => {
    expect(lowResolutionImageProblems(base)).toEqual([]);
  });
  it('reports the lowest image, ignoring masks, icons and sharp figures', () => {
    const p = lowResolutionImageProblems({ ...base, images: parsePdfimages(SAMPLE) });
    expect(p).toHaveLength(1);
    expect(p[0]?.rule).toBe('low-resolution-image');
    expect(p[0]?.location).toEqual({ page: 2 });
    expect(p[0]?.message).toBe('3 images below 150 dpi (lowest: 72 dpi, 400×300 px, page 2)');
    expect(p[0]?.data).toEqual({ minDpi: 150, pages: [2, 5, 7], lowestDpi: 72 });
  });
  it('uses the smaller of the two directions and a custom threshold', () => {
    const facts = { ...base, images: parsePdfimages(SAMPLE) };
    expect(lowResolutionImageProblems(facts, { minDpi: 100 })[0]?.message).toContain(
      '1 image below 100 dpi',
    );
    expect(lowResolutionImageProblems(facts, { minDpi: 70 })).toEqual([]);
  });
  it('is part of the measured problems and documented', () => {
    const facts = { ...base, images: parsePdfimages(SAMPLE) };
    expect(measuredPdfProblems(facts).map((p) => p.rule)).toEqual(['low-resolution-image']);
    expect(getRule('low-resolution-image')?.fix).toContain('pdfimages');
  });

  it('applies profile figure settings: threshold, error severity, off', () => {
    const facts = { ...base, images: parsePdfimages(SAMPLE) };
    const opts = figureOptions({ figures: { minDpi: 200, severity: 'error' } });
    const p = measuredPdfProblems(facts, opts);
    expect(p[0]?.severity).toBe('error');
    expect(p[0]?.message).toContain('below 200 dpi');
    expect(measuredPdfProblems(facts, figureOptions({ figures: { severity: 'off' } }))).toEqual([]);
    expect(figureOptions(undefined)).toEqual({});
  });

  it('matches the golden file (oracle for the Rust port)', () => {
    const cases = [SAMPLE, HEADER, ''].map((text) => {
      const images = parsePdfimages(text);
      return { text, images, problems: lowResolutionImageProblems({ ...base, images }) };
    });
    const json = `${JSON.stringify(cases, null, 2)}\n`;
    if (process.env.OVERFULL_UPDATE_GOLDEN === '1' || !existsSync(GOLDEN))
      writeFileSync(GOLDEN, json);
    expect(readFileSync(GOLDEN, 'utf8')).toBe(json);
  });
});
