/** anonymity-image-metadata: names and paths in figure metadata. */
import { describe, expect, it } from 'vitest';
import { getRule, resolveProfile, venueCheck } from '../src/index.js';

const bytes = (...parts: (string | number[])[]): Uint8Array => {
  const out: number[] = [];
  for (const p of parts) {
    if (typeof p === 'string') for (const c of p) out.push(c.charCodeAt(0));
    else out.push(...p);
  }
  return Uint8Array.from(out);
};
const u32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const chunk = (type: string, body: string) => bytes(u32(body.length), type, body, [0, 0, 0, 0]);
const png = (...chunks: Uint8Array[]) =>
  bytes(
    [137],
    'PNG\r\n',
    [26, 10],
    ...chunks.map((c) => Array.from(c)),
    Array.from(chunk('IEND', '')),
  );

const run = (images: { path: string; bytes: Uint8Array }[]) =>
  venueCheck(resolveProfile('double-blind'), {
    images,
    texFiles: [{ path: 'main.tex', content: '\\author{Anonymous}' }],
  }).problems.filter((p) => p.rule === 'anonymity-image-metadata');

describe('anonymity-image-metadata', () => {
  it('is documented', () => {
    expect(getRule('anonymity-image-metadata')?.severity).toBe('warning');
  });
  it('reports a PNG Author field and a path in a Source field', () => {
    const p = run([
      {
        path: 'fig/a.png',
        bytes: png(
          chunk('tEXt', 'Author\0Jane Smith'),
          chunk('tEXt', 'Source\0/home/jsmith/data/x.csv'),
        ),
      },
    ]);
    expect(p.map((x) => x.data)).toEqual([
      { file: 'fig/a.png', field: 'Author' },
      { file: 'fig/a.png', field: 'Source' },
    ]);
  });
  it('reports a JPEG EXIF Artist', () => {
    const val = 'Jane Smith\0';
    const tiff = bytes(
      'MM\0*',
      [0, 0, 0, 8],
      [0, 1],
      [0x01, 0x3b, 0, 2],
      u32(val.length),
      u32(26),
      [0, 0, 0, 0],
      val,
    );
    const app1 = bytes('Exif\0\0', Array.from(tiff));
    const len = app1.length + 2;
    const jpg = bytes(
      [0xff, 0xd8, 0xff, 0xe1, len >> 8, len & 255],
      Array.from(app1),
      [0xff, 0xd9],
    );
    const p = run([{ path: 'a.jpg', bytes: jpg }]);
    expect(p).toHaveLength(1);
    expect(p[0]?.data).toEqual({ file: 'a.jpg', field: 'Artist' });
  });
  it('reports PDF figure Author and XMP creator', () => {
    const pdf = bytes(
      '%PDF-1.5\n<< /Author (Jane Smith) /Producer (matplotlib) >>\n<x:xmpmeta><dc:creator><rdf:Seq><rdf:li>J. Smith</rdf:li></rdf:Seq></dc:creator></x:xmpmeta>',
    );
    const p = run([{ path: 'f.pdf', bytes: pdf }]);
    expect(p.map((x) => (x.data as { field: string }).field)).toEqual(['Author', 'dc:creator']);
  });
  it('ignores tool names, anonymous values and non-images', () => {
    expect(
      run([
        {
          path: 'a.png',
          bytes: png(chunk('tEXt', 'Software\0matplotlib 3.8'), chunk('tEXt', 'Author\0Anonymous')),
        },
        { path: 'b.png', bytes: bytes('not a png') },
        { path: 'c.pdf', bytes: bytes('%PDF-1.4 /Producer (pdfTeX-1.40)') },
      ]),
    ).toEqual([]);
  });
});
