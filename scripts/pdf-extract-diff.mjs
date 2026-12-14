#!/usr/bin/env node
// Differential run for the Rust PDF fact extraction (docs/design/rust-rewrite.md, phase 3).
//
//   node scripts/pdf-extract-diff.mjs [--no-synthetic] [--verbose] [file.pdf ...]
//
// Runs `extractPdfFacts` of the TypeScript (pdf.js, from packages/core/src/pdf/extract.ts)
// and the Rust `extract_pdf_facts` (the `extract` example of crates/overfull-pdf) on every PDF
// in the repository, on the PDFs of tests/papers when pdflatex is installed, and on small
// synthetic PDFs written by this script (small text, rotation, crop boxes, struct trees,
// XMP, viewer preferences). It prints the field-level differences, sorted into
//   fail       a fact that drives a rule differs (see docs/design/rust-rewrite.md)
//   tolerated  a documented deviation (white space in text, sub-point rectangles)
// Exit 0 when no file has a failing difference, 1 when one has, 2 on a usage error.
// OVERFULL_PDF_EXTRACT points at a prebuilt `extract` binary; else cargo builds it.

import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const args = process.argv.slice(2);
const verbose = args.includes('--verbose');
const synthetic = !args.includes('--no-synthetic');
const given = args.filter((a) => !a.startsWith('--'));

// ---- synthetic PDFs -------------------------------------------------------------------

/** A PDF from `objects` (1-based; strings are written as is), root object 1. */
function buildPdf(objects, { trailer = '', version = '1.7' } = {}) {
  let out = `%PDF-${version}\n`;
  const offsets = [];
  objects.forEach((body, i) => {
    offsets.push(Buffer.byteLength(out, 'latin1'));
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
  });
  const xref = Buffer.byteLength(out, 'latin1');
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const o of offsets) out += `${String(o).padStart(10, '0')} 00000 n \n`;
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R ${trailer} >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, 'latin1');
}

const stream = (content) => `<< /Length ${content.length} >>\nstream\n${content}\nendstream`;
const FONT = '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>';

/**
 * Pages are `{ content, extra }`; objects: 1 catalog, 2 pages, 3 font, then per page the
 * page and its content stream. `catalog` and `trailer` add entries, `more` extra objects.
 */
function simple(pages, { catalog = '', trailer = '', more = [], pageEntries = '' } = {}) {
  const first = 4 + more.length;
  const kids = pages.map((_, i) => `${first + i * 2} 0 R`).join(' ');
  const objects = [
    `<< /Type /Catalog /Pages 2 0 R ${catalog} >>`,
    `<< /Type /Pages /Kids [${kids}] /Count ${pages.length} ${pageEntries} >>`,
    FONT,
    ...more,
  ];
  pages.forEach((p, i) => {
    objects.push(
      `<< /Type /Page /Parent 2 0 R /Contents ${first + i * 2 + 1} 0 R /Resources << /Font << /F1 3 0 R >> >> ${p.extra ?? ''} >>`,
    );
    objects.push(stream(p.content));
  });
  return buildPdf(objects, { trailer });
}

const text = (x, y, size, s, font = 'F1') => `BT /${font} ${size} Tf ${x} ${y} Td (${s}) Tj ET`;

function syntheticPdfs() {
  const out = new Map();
  out.set(
    'small-text.pdf',
    simple([
      {
        content: [
          text(72, 700, 12, 'Normal body text at twelve points'),
          text(72, 680, 6, 'Tiny axis label'),
          text(72, 670, 4, 'Smaller legend entry'),
          text(72, 660, 6.55, 'Footnote size'),
          'q 0.5 0 0 0.5 0 0 cm',
          text(144, 1280, 10, 'Scaled to five points'),
          'Q',
          text(72, 640, 3, 'x'),
          text(72, 630, 0.4, 'invisible'),
        ].join('\n'),
      },
    ]),
  );
  out.set(
    'two-column.pdf',
    simple([
      {
        content: [
          text(72, 700, 11, 'Left column first line'),
          text(72, 686, 11, 'Left column second line'),
          text(320, 700, 11, 'Right column first line'),
          text(320, 686, 11, 'Right column wide line that reaches far out'),
          text(300, 40, 9, '3'),
          text(10, 400, 8, '17'),
        ].join('\n'),
      },
    ]),
  );
  out.set(
    'rotated.pdf',
    simple([{ content: text(72, 700, 12, 'Rotated page text'), extra: '/Rotate 90' }], {
      pageEntries: '/MediaBox [0 0 595 842]',
    }),
  );
  out.set(
    'cropbox.pdf',
    simple(
      [
        {
          content: text(100, 500, 10, 'Inside the crop box'),
          extra: '/CropBox [50 50 400 600]',
        },
        { content: text(10, 20, 10, 'Second page, inherited box') },
      ],
      { pageEntries: '/MediaBox [0 0 500 700]' },
    ),
  );
  out.set('empty-page.pdf', simple([{ content: '' }]));
  out.set(
    'a4-two-pages.pdf',
    simple(
      [
        {
          content:
            text(72, 770, 10, 'First page of an A4 file') + '\n' + text(72, 100, 10, 'Bottom'),
        },
        { content: text(100, 700, 10, 'Second page') },
      ],
      { pageEntries: '/MediaBox [0 0 595.276 841.89]' },
    ),
  );

  // Metadata: info strings (UTF-16 and PDFDoc), XMP, Lang, viewer preferences.
  const xmp = `<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:pdfuaid="http://www.aiim.org/pdfua/ns/id/">
<dc:title><rdf:Alt><rdf:li xml:lang="x-default">XMP Title</rdf:li></rdf:Alt></dc:title>
<dc:creator><rdf:Seq><rdf:li>Ada Lovelace</rdf:li><rdf:li>Grace Hopper</rdf:li></rdf:Seq></dc:creator>
<dc:language><rdf:Bag><rdf:li>de-DE</rdf:li></rdf:Bag></dc:language>
<pdfuaid:part>1</pdfuaid:part>
</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>`;
  const info =
    '<< /Title <FEFF00540069007400E4006C0065> /Author (Plain Author) /Subject (  ) /Producer (Synth) /Creator (Hand) >>';
  out.set(
    'metadata.pdf',
    simple([{ content: text(72, 700, 12, 'Metadata test') }], {
      catalog:
        '/Metadata 4 0 R /Lang (en-GB) /MarkInfo << /Marked true >> /ViewerPreferences << /DisplayDocTitle true >>',
      trailer: '/Info 5 0 R',
      more: [
        `<< /Type /Metadata /Subtype /XML /Length ${xmp.length} >>\nstream\n${xmp}\nendstream`,
        info,
      ],
    }),
  );
  out.set(
    'metadata-no-title.pdf',
    simple([{ content: text(72, 700, 12, 'No info title') }], {
      catalog: '/ViewerPreferences << /NonFullScreenPageMode /UseNone >>',
    }),
  );

  // Structure tree: marked content, a RoleMap, Alt text, a figure without Alt and one on page 2.
  const marked = (mcid, tag, body) => `/${tag} << /MCID ${mcid} >> BDC\n${body}\nEMC`;
  const page1 = [
    marked(0, 'P', text(72, 700, 12, 'A paragraph')),
    marked(1, 'Figure', text(72, 600, 12, 'Fig')),
    marked(2, 'Figure', text(72, 500, 12, 'Fig two')),
  ].join('\n');
  const page2 = [marked(0, 'Figure', text(72, 700, 12, 'Page two figure'))].join('\n');
  // objects: 4 StructTreeRoot, 5 Document, 6 P, 7 Fig1, 8 Fig2 (custom role), 9 Fig3 (page 2),
  // then pages 10..13
  const pageRef = (n) => `${n} 0 R`;
  const objs = [
    '<< /Type /StructTreeRoot /K 5 0 R /RoleMap << /Pic /Figure /Pic2 /Pic >> >>',
    '<< /Type /StructElem /S /Document /P 4 0 R /K [6 0 R 7 0 R 8 0 R 9 0 R] >>',
    `<< /Type /StructElem /S /P /P 5 0 R /Pg ${pageRef(10)} /K 0 >>`,
    `<< /Type /StructElem /S /Figure /P 5 0 R /Pg ${pageRef(10)} /K 1 /Alt (A plot of the \\\\ results (smoothed)) >>`,
    `<< /Type /StructElem /S /Pic2 /P 5 0 R /Pg ${pageRef(10)} /K [<< /Type /MCR /Pg ${pageRef(10)} /MCID 2 >>] >>`,
    `<< /Type /StructElem /S /Figure /P 5 0 R /Pg ${pageRef(12)} /K 0 /Alt <FEFF004F006200620069006C00640020039A> >>`,
  ];
  const first = 4 + objs.length;
  const all = [
    '<< /Type /Catalog /Pages 2 0 R /StructTreeRoot 4 0 R /MarkInfo << /Marked true >> /Lang (en-US) >>',
    `<< /Type /Pages /Kids [${first} 0 R ${first + 2} 0 R] /Count 2 >>`,
    FONT,
    ...objs,
  ];
  for (const [i, c] of [page1, page2].entries()) {
    all.push(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents ${first + i * 2 + 1} 0 R /Resources << /Font << /F1 3 0 R >> >> /StructParents ${i} >>`,
    );
    all.push(stream(c));
  }
  out.set('struct-figures.pdf', buildPdf(all));
  // A tagged file with a struct tree root but no content marked up.
  out.set(
    'struct-empty.pdf',
    buildPdf([
      '<< /Type /Catalog /Pages 2 0 R /StructTreeRoot 4 0 R /MarkInfo << /Marked true >> >>',
      '<< /Type /Pages /Kids [5 0 R] /Count 1 >>',
      FONT,
      '<< /Type /StructTreeRoot /K [] >>',
      '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R /Resources << /Font << /F1 3 0 R >> >> >>',
      stream(text(72, 700, 12, 'Marked but empty tree')),
    ]),
  );
  return out;
}

// ---- inputs ---------------------------------------------------------------------------

function* walk(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (['node_modules', 'target', '.git'].includes(e.name)) continue;
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* walk(p);
    else if (e.name.endsWith('.pdf')) yield p;
  }
}

const work = mkdtempSync(join(tmpdir(), 'pdf-extract-diff-'));
process.on('exit', () => rmSync(work, { recursive: true, force: true }));

const inputs = [];
if (given.length) inputs.push(...given.map((g) => resolve(g)));
else {
  inputs.push(...walk(ROOT));
  // Papers of tests/papers, when LaTeX is installed.
  const papers = join(ROOT, 'tests/papers');
  if (spawnSync('pdflatex', ['--version']).status === 0) {
    for (const d of readdirSync(papers, { withFileTypes: true })) {
      if (!d.isDirectory()) continue;
      const dir = join(work, 'paper-' + d.name);
      mkdirSync(dir);
      spawnSync('cp', ['-r', `${join(papers, d.name)}/.`, dir]);
      const r = spawnSync('pdflatex', ['-interaction=nonstopmode', '-halt-on-error', 'main.tex'], {
        cwd: dir,
        timeout: 120000,
      });
      const pdf = join(dir, 'main.pdf');
      if (r.status === 0) inputs.push(pdf);
      else console.error(`skipped paper ${d.name}: pdflatex failed`);
    }
  } else console.error('pdflatex not installed: tests/papers are not built');
  if (synthetic) {
    const dir = join(work, 'synthetic');
    mkdirSync(dir);
    for (const [name, data] of syntheticPdfs()) {
      writeFileSync(join(dir, name), data);
      inputs.push(join(dir, name));
    }
  }
}

// ---- the two extractors ---------------------------------------------------------------

const req = createRequire(join(ROOT, 'packages/cli/package.json'));
globalThis.pdfjsWorker = await import(req.resolve('pdfjs-dist/legacy/build/pdf.worker.mjs'));
const pdfjs = await import(req.resolve('pdfjs-dist/legacy/build/pdf.mjs'));
const { extractPdfFacts } = await import(
  pathToFileURL(join(ROOT, 'packages/core/src/pdf/extract.ts')).href
);

let bin = process.env.OVERFULL_PDF_EXTRACT;
if (!bin) {
  const b = spawnSync(
    'cargo',
    [
      'build',
      '--release',
      '-q',
      '-p',
      'overfull-pdf',
      '--features',
      'extract',
      '--example',
      'extract',
    ],
    { cwd: ROOT, stdio: 'inherit' },
  );
  if (b.status !== 0) process.exit(2);
  bin = join(ROOT, 'target/release/examples/extract');
}

// ---- comparison -----------------------------------------------------------------------

const collapse = (s) => s.replace(/\s+/gu, ' ').trim();
const noSpace = (s) => s.replace(/\s+/gu, '');

/** Differences as { path, ts, rust, kind } with kind 'fail' or 'tolerated'. */
function compare(ts, rs) {
  const diffs = [];
  const add = (path, a, b, kind = 'fail') => diffs.push({ path, ts: a, rust: b, kind });
  const same = (path, a, b) => {
    if (JSON.stringify(a) !== JSON.stringify(b)) add(path, a, b);
  };
  same('pageCount', ts.pageCount, rs.pageCount);
  for (const k of ['tagged', 'hasStructTree', 'language', 'title', 'displayDocTitle', 'pdfua'])
    same(k, ts[k], rs[k]);
  for (const k of ['title', 'author', 'subject', 'keywords', 'creator', 'producer', 'pdfVersion'])
    same(`info.${k}`, ts.info[k], rs.info[k]);
  for (const k of ['title', 'language', 'creators', 'pdfuaPart'])
    same(`xmp.${k}`, ts.xmp[k], rs.xmp[k]);
  same('figures', ts.figures, rs.figures);
  const n = Math.min(ts.pages.length, rs.pages.length);
  for (let i = 0; i < n; i++) {
    const a = ts.pages[i];
    const b = rs.pages[i];
    const at = `pages[${i}]`;
    same(`${at}.widthMm`, a.widthMm, b.widthMm);
    same(`${at}.heightMm`, a.heightMm, b.heightMm);
    if (a.text !== b.text) {
      // The words must agree; only the white space (and the line breaks) may differ.
      // pdf.js drops glyphs beyond the page edge; Rust keeps them (documented deviation).
      const offPage =
        b.textBox &&
        b.textBox.rightMm > b.widthMm &&
        noSpace(b.text).startsWith(noSpace(a.text).slice(0, 20)) &&
        noSpace(b.text).length > noSpace(a.text).length;
      if (noSpace(a.text) !== noSpace(b.text))
        add(`${at}.text`, a.text, b.text, offPage ? 'tolerated' : 'fail');
      else if (collapse(a.text) !== collapse(b.text))
        add(`${at}.text`, a.text, b.text, 'tolerated');
    }
    if (!a.textBox !== !b.textBox) add(`${at}.textBox`, a.textBox, b.textBox);
    else if (a.textBox) {
      for (const k of Object.keys(a.textBox)) {
        const d = Math.abs(a.textBox[k] - b.textBox[k]);
        if (d <= 1e-9) continue;
        // pdf.js drops glyphs that start beyond the page edge, so a line that runs off
        // the page is measured short; Rust measures the whole line (a documented deviation).
        const offPage =
          k === 'rightMm' && b.textBox[k] > a.widthMm && a.textBox[k] <= a.widthMm + 1;
        add(
          `${at}.textBox.${k}`,
          a.textBox[k],
          b.textBox[k],
          d <= 0.2 || offPage ? 'tolerated' : 'fail',
        );
      }
      for (const e of ['left', 'right', 'top', 'bottom']) {
        const x = a.textEdges?.[e];
        const y = b.textEdges?.[e];
        if (!x || !y) {
          if (x !== y) add(`${at}.textEdges.${e}`, x, y);
          continue;
        }
        if (collapse(x.text) !== collapse(y.text))
          add(
            `${at}.textEdges.${e}.text`,
            x.text,
            y.text,
            y.text.startsWith(x.text) ? 'tolerated' : 'fail',
          );
        const worst = Math.max(...x.rect.map((v, j) => Math.abs(v - y.rect[j])));
        if (worst > 0.5) add(`${at}.textEdges.${e}.rect`, x.rect, y.rect, 'tolerated');
      }
    }
    // Small text: the same words at the same sizes, in any order of equal sizes.
    const key = (l) => (l ?? []).map((t) => `${t.sizePt}|${t.text}`).sort();
    if (JSON.stringify(key(a.smallText)) !== JSON.stringify(key(b.smallText)))
      add(`${at}.smallText`, a.smallText, b.smallText);
  }
  return diffs;
}

const short = (v) => {
  const s = JSON.stringify(v);
  return s && s.length > 160 ? `${s.slice(0, 157)}...` : s;
};

let failing = 0;
let tolerated = 0;
let identical = 0;
for (const file of inputs) {
  const name = relative(ROOT, file).startsWith('..')
    ? file.replace(`${work}/`, '')
    : relative(ROOT, file);
  const data = new Uint8Array(readFileSync(file));
  let ts;
  try {
    ts = JSON.parse(JSON.stringify(await extractPdfFacts(data, pdfjs)));
  } catch (e) {
    console.log(`SKIP ${name}: pdf.js failed (${e.message})`);
    continue;
  }
  const r = spawnSync(bin, [file], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (r.status !== 0) {
    console.log(`FAIL ${name}: Rust failed: ${r.stderr.trim()}`);
    failing++;
    continue;
  }
  const diffs = compare(ts, JSON.parse(r.stdout));
  const fails = diffs.filter((d) => d.kind === 'fail');
  if (fails.length) failing++;
  else if (diffs.length) tolerated++;
  else identical++;
  const label = fails.length ? 'FAIL' : diffs.length ? 'ok~ ' : 'ok  ';
  console.log(`${label} ${name} (${ts.pageCount} pages)`);
  for (const d of diffs) {
    if (d.kind === 'tolerated' && !verbose) continue;
    console.log(
      `     ${d.kind === 'fail' ? '!' : '~'} ${d.path}: ts=${short(d.ts)} rust=${short(d.rust)}`,
    );
  }
}
console.log(
  `\n${inputs.length} PDFs: ${identical} identical, ${tolerated} with tolerated differences only, ${failing} failing`,
);
process.exit(failing ? 1 : 0);
