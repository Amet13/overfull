#!/usr/bin/env node
// Differential fuzzing of the anonymity identity checks (`anonymity-pdf-path`,
// `anonymity-git-identity`, `anonymity-pdfauthor-source`, `anonymity-figure-filename`,
// `anonymity-image-metadata`), the `style-file-modified` check and the venue check
// orchestration (packages/core/src/venue/check.ts) against the Rust crate `overfull-venue`
// (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-venue --example identity
//   node scripts/identity-fuzz.mjs [--rounds 900] [--seed 1]
//   node scripts/identity-fuzz.mjs --capture   rewrite tests/golden/venue-identity/cases.json
//
// Exits 1 on the first divergence.

import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
registerHooks({
  resolve(specifier, context, nextResolve) {
    try {
      return nextResolve(specifier, context);
    } catch (error) {
      if (
        error?.code === 'ERR_MODULE_NOT_FOUND' &&
        (specifier.startsWith('./') || specifier.startsWith('../')) &&
        specifier.endsWith('.js')
      ) {
        return nextResolve(`${specifier.slice(0, -3)}.ts`, context);
      }
      throw error;
    }
  },
});
const { pdfPathProblems } = await import('../packages/core/src/venue/anonymity.ts');
const { gitIdentityProblems } = await import('../packages/core/src/venue/git-identity.ts');
const { pdfauthorSourceProblems, figureFilenameProblems } = await import(
  '../packages/core/src/venue/source-metadata.ts'
);
const { imageMetadataProblems } = await import('../packages/core/src/venue/image-metadata.ts');
const { styleFileProblems } = await import('../packages/core/src/venue/style-file.ts');
const { venueCheck } = await import('../packages/core/src/venue/check.ts');
const { resolveProfile, builtinProfiles } = await import('../packages/core/src/venue/profiles.ts');
const { venueProfileData } = await import('../packages/core/src/venue/venues.generated.ts');
const { sha256Hex } = await import('../packages/core/src/refs/sha256.ts');

const bin = join(ROOT, 'target/release/examples/identity');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 900);
const capture = process.argv.includes('--capture');
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const chance = (p) => random() < p;

const PATHS = [
  '/home/jsmith/paper/main.tex',
  '/Users/jane.doe/Documents',
  '/home/root/x',
  '/home/runner/work',
  '/home/runnerx/work',
  '/Users/Shared/x',
  '/home/a/b',
  '/home/ab/b',
  'C:\\Users\\John Smith\\Desktop\\',
  'C:/Users/Public/x',
  'D:\\\\Users\\\\bob\\\\x\\\\',
  'C:\\Users\\Default\\',
  'C:\\Users\\Defaultx\\',
  '/usr/home/jsmith/',
  'file:///home/émile/x/',
];
const TEXTS = [
  '',
  'Intro',
  'Jane Smith wrote this',
  'jane   smith',
  'JANE\u00a0SMITH',
  'Zoë Müller and Co',
  'zoë müller',
  'by janesmith',
  'github.com/janesmith/repo',
  'janesmith/x',
  '@janesmith',
  'janesmith.dev',
  'janesmithx',
  'xjanesmith',
  'a janesmith b',
  'JaneSmith',
  'Smith, Jane',
  'the jdoe repo',
  'Ünal Çelik',
  'Dr. Bob Ray-Jones',
  'Jane Smith\nand Jane Smith',
];
const NAMES = [
  'Jane Smith',
  'Jane  Smith',
  ' Jane Smith ',
  'Zoë Müller',
  'Bob',
  'B Smith',
  'jdoe',
  'Ünal Çelik',
  'Jane (J.) Smith',
  'A.B. Smith',
  'Jane Sm1th',
  '',
  'Bob Ray-Jones',
  'x+y z?q',
];
const OWNERS = ['janesmith', 'jdoe', 'abc', 'abcd', 'Zoë', 'zoëm', 'a.b-c', 'ünal', '    ', 'x_y'];
const INFO_VALUES = [
  undefined,
  '',
  'Anonymous',
  'Jane Smith',
  'Paper by Zoë Müller',
  ...PATHS,
  'LaTeX with hyperref',
  'pdfTeX-1.40.25',
  'A study of jdoe things',
];

const infoField = () => (chance(0.5) ? pick(INFO_VALUES) : pick([...PATHS, ...TEXTS]));
const facts = () => {
  if (chance(0.15)) return undefined;
  const info = {};
  for (const k of ['title', 'author', 'subject', 'keywords', 'creator', 'producer']) {
    if (chance(0.4)) info[k] = infoField();
  }
  return {
    pageCount: 1 + int(3),
    pages: Array.from({ length: int(4) }, (_, i) => ({
      number: chance(0.05) ? 0 : i + 1,
      text: Array.from({ length: int(4) }, () => pick([...TEXTS, ...PATHS])).join(
        pick(['\n', ' ', ' / ']),
      ),
      widthMm: 210,
      heightMm: 297,
    })),
    info,
    xmp: chance(0.2) ? { creators: pick([['Jane Smith'], ['Anonymous']]) } : {},
  };
};

const TEX_PIECES = [
  '\\hypersetup{pdfauthor={Jane Smith}}',
  '\\hypersetup{pdfauthor=Jane Smith, colorlinks}',
  '\\hypersetup{pdfauthor={Anonymous}}',
  '\\hypersetup{pdfauthor=\\me}',
  '\\hypersetup{pdfauthor={\\me\\ and \\you}}',
  '\\hypersetup{PdfAuthor = {Bob Ray}}',
  '\\hypersetup{xpdfauthor={Bob Ray}}',
  '\\hypersetup{pdfauthor={}}',
  '\\hypersetup{pdfauthor=}',
  '\\hypersetup{pdfauthor={\\textbf{Zoë Müller}}}',
  '\\hypersetup{pdfauthor={Submission 4}}',
  '\\hypersetup{pdfauthor={A very long author name that goes on and on and on for sixty chars and more}}',
  '\\hypersetup{pdfauthor=\\foo@ bar}',
  '\\usepackage[pdfauthor={Jane Smith},colorlinks]{hyperref}',
  '\\usepackage[pdfauthor=\\me]{hyperref}',
  '\\usepackage[pdfauthor=Jane]{hyperref,xcolor}',
  '\\usepackage[pdfauthor=Jane]{xcolor}',
  '\\usepackage{hyperref}',
  '\\RequirePackage[pdfauthor=Bob Ray]{hyperref}',
  '\\pdfinfo{/Author (Jane Smith) /Title (X)}',
  '\\pdfinfo{/Author (Anonymous)}',
  '\\pdfinfo{/Author ()}',
  '\\newcommand{\\me}{Jane Smith}',
  '\\newcommand{\\you}{Bob}',
  '\\def\\foo{Q}',
  '\\newcommand{\\foo}{\\me}',
  '\\author{Jane Smith \\and Bob Ray}',
  '\\author{Zoë Müller\\thanks{x}}',
  '\\author{Anonymous}',
  '\\author{\\me}',
  '\\author{Jane Smith \\\\ MIT \\and Ünal Çelik}',
  '\\author{J. Doe, University of X; Max Lopez-Ruiz}',
  '\\includegraphics{figs/smith_fig2.pdf}',
  '\\includegraphics[width=3cm]{Lopez-ablation.png}',
  '\\includegraphics{ablationSmithPlot.jpg}',
  '\\includegraphics{x/fig.pdf}',
  '\\includegraphics{zoë_müller.png}',
  '\\includegraphics{jane\\smith.png}',
  '\\includegraphics{Ray.png}',
  '\\includegraphics{  Jane_Smith.v2.final  }',
  '\\includegraphics{doe.tar.gz}',
  '\\includegraphics{ÜNAL.png}',
  '% \\hypersetup{pdfauthor={Jane Smith}}',
  'text',
  '\n',
];
const texFiles = () => {
  if (chance(0.08)) return undefined;
  return Array.from({ length: int(4) }, (_, i) => ({
    path: pick([`m${i}.tex`, `d/m${i}.tex`, `m${i}.sty`]),
    content: Array.from({ length: int(7) }, () => pick(TEX_PIECES)).join(pick(['', ' ', '\n'])),
  }));
};

// Image files.
const enc = (s) => [...Buffer.from(s, 'utf8')];
const lat = (s) => [...Buffer.from(s, 'latin1')];
const be32 = (n) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const chunk = (type, data) => [...be32(data.length), ...lat(type), ...data, 0, 0, 0, 0];
const XMP_BODIES = [
  '<x:xmpmeta><rdf:RDF><rdf:Description><dc:creator><rdf:Seq><rdf:li>Jane Smith</rdf:li></rdf:Seq></dc:creator></rdf:Description></rdf:RDF></x:xmpmeta>',
  '<x:xmpmeta><dc:creator>Zoë Müller</dc:creator><xmp:CreatorTool>GIMP</xmp:CreatorTool></x:xmpmeta>',
  '<x:xmpmeta><dc:creator><rdf:Bag><rdf:li xml:lang="x">Anonymous</rdf:li><rdf:li> </rdf:li></rdf:Bag></dc:creator></x:xmpmeta>',
  '<x:xmpmeta><dc:rights><rdf:Alt><rdf:li>(c) Jane Smith</rdf:li></rdf:Alt></dc:rights><dc:title>/home/jsmith/x</dc:title></x:xmpmeta>',
  '<x:xmpmeta><pdf:Author attr="1"><b>Bob</b> Ray</pdf:Author></x:xmpmeta>',
  '<x:xmpmeta><photoshop:Credit>Getty</photoshop:Credit><dc:source>C:\\Users\\bob\\x\\</dc:source></x:xmpmeta>',
  '<x:xmpmeta><dc:creator>a > b < c</dc:creator></x:xmpmeta>',
  '\ufeff<x:xmpmeta><dc:creator>😀 Jane Smith</dc:creator></x:xmpmeta>',
];
const META = [
  ['Author', 'Jane Smith'],
  ['Author', 'Anonymous'],
  ['Author', 'J'],
  ['Artist', 'Bob Ray-Jones'],
  ['Copyright', '(c) 2025 Blind Review'],
  ['Copyright', 'Zoë Müller'],
  ['Software', 'matplotlib'],
  ['Software', '/home/jsmith/venv/bin/python'],
  ['Comment', 'made in C:\\Users\\jsmith\\Desktop\\'],
  ['Description', 'Jane Smith'],
  ['Creator', 'Redacted'],
  ['OWNER', 'jane smith'],
  ['Title', 'a'.repeat(60)],
];
const png = () => {
  const out = [0x89, ...lat('PNG\r\n'), 0x1a, 0x0a];
  for (let i = int(4); i >= 0; i--) {
    const [k, v] = pick(META);
    switch (int(4)) {
      case 0:
        out.push(...chunk('tEXt', [...lat(k), 0, ...enc(v)]));
        break;
      case 1:
        out.push(
          ...chunk('iTXt', [
            ...enc(k),
            0,
            pick([0, 1, 0]),
            pick([0, 0, 1]),
            ...enc(pick(['', 'en'])),
            0,
            ...enc(pick(['', 'tr'])),
            0,
            ...enc(v),
          ]),
        );
        break;
      case 2:
        out.push(
          ...chunk('iTXt', [...enc('XML:com.adobe.xmp'), 0, 0, 0, 0, 0, ...enc(pick(XMP_BODIES))]),
        );
        break;
      default:
        out.push(...chunk(pick(['tIME', 'pHYs']), [1, 2, 3]));
    }
  }
  if (chance(0.8))
    out.push(
      ...chunk(pick(['IDAT', 'IEND']), [0]),
      ...chunk('tEXt', [...lat('Author'), 0, ...enc('after')]),
    );
  return out;
};
const exifBlock = () => {
  const le = chance(0.5);
  const u16 = (n) => (le ? [n & 255, n >> 8] : [n >> 8, n & 255]);
  const u32 = (n) => (le ? [n & 255, (n >> 8) & 255, (n >> 16) & 255, n >>> 24] : be32(n));
  const items = Array.from({ length: 1 + int(3) }, () => ({
    tag: pick([270, 305, 315, 33432, 271]),
    type: pick([2, 2, 2, 3]),
    text:
      pick(['Jane Smith', 'Cam', 'Zoë', '/home/jsmith/x.py', 'ab', '']) + pick(['\0', '', '\0\0']),
  }));
  const n = items.length;
  let data = [];
  const base = 8 + 2 + n * 12 + 4;
  const entries = [];
  for (const it of items) {
    const bytes = lat(it.text);
    let value;
    if (bytes.length <= 4) {
      value = [...bytes, 0, 0, 0, 0].slice(0, 4);
    } else {
      value = u32(base + data.length);
      data = [...data, ...bytes];
    }
    entries.push(...u16(it.tag), ...u16(it.type), ...u32(bytes.length), ...value);
  }
  return [
    ...lat('Exif\0\0'),
    ...(le ? lat('II') : lat('MM')),
    ...u16(42),
    ...u32(8),
    ...u16(n),
    ...entries,
    0,
    0,
    0,
    0,
    ...data,
  ];
};
const seg = (marker, data) => [
  0xff,
  marker,
  (data.length + 2) >> 8,
  (data.length + 2) & 255,
  ...data,
];
const jpeg = () => {
  const out = [0xff, 0xd8];
  for (let i = int(4); i >= 0; i--) {
    switch (int(4)) {
      case 0:
        out.push(
          ...seg(0xe1, [...lat('http://ns.adobe.com/xap/1.0/\0'), ...enc(pick(XMP_BODIES))]),
        );
        break;
      case 1:
        out.push(...seg(0xe1, exifBlock()));
        break;
      case 2:
        out.push(...seg(0xfe, lat(pick(META)[1])));
        break;
      default:
        out.push(...seg(0xe0, lat('JFIF\0')));
    }
  }
  if (chance(0.8)) out.push(0xff, 0xda, 0, 2, 9, 9);
  return out;
};
const pdf = () => {
  let s = '%PDF-1.5\n';
  for (let i = int(5); i >= 0; i--) {
    const key = pick(['Author', 'Title', 'Subject', 'Keywords', 'Creator', 'Producer', 'Other']);
    const v = pick([
      'Jane Smith',
      'Anonymous',
      'a \\(b\\) c',
      'x\\\\y',
      '/home/jsmith/',
      'Zoë',
      '',
      'q\\\nr',
      'n'.repeat(310),
    ]);
    s += `1 0 obj\n<< /${key}${pick([' ', '', '\n'])}(${v}) >>\nendobj\n`;
  }
  if (chance(0.5)) s += pick(XMP_BODIES.slice(1)).replace('\ufeff', '');
  return lat([...s].map((c) => (c.charCodeAt(0) > 255 ? '?' : c)).join(''));
};
const mutate = (bytes) => {
  const out = [...bytes];
  if (chance(0.15)) out.length = int(out.length + 1);
  if (chance(0.15) && out.length) out[int(out.length)] = int(256);
  return out;
};
const hex = (bytes) => bytes.map((b) => b.toString(16).padStart(2, '0')).join('');
const images = () => {
  if (chance(0.15)) return undefined;
  return Array.from({ length: int(4) }, () => {
    const kind = int(5);
    const base = [
      [png, pick(['a.png', 'B.PNG', 'img/c.png'])],
      [jpeg, pick(['a.jpg', 'B.JPEG', 'c.jpeg', 'd.JPG'])],
      [pdf, pick(['a.pdf', 'F.PDF'])],
      [png, pick(['a.jpg', 'a.txt', 'a.pngx'])],
      [() => [...lat('GIF89a'), 1, 2, 3], pick(['a.png', 'a.gif'])],
    ][kind];
    return { path: base[1], hex: hex(chance(0.3) ? mutate(base[0]()) : base[0]()) };
  });
};

// Venue check inputs.
const PROFILE_NAMES = [...Object.keys(builtinProfiles), ...Object.keys(venueProfileData)];
const ALLOW = [[], ['todo'], ['color'], ['lorem'], undefined];
const profile = (styleContents) => {
  const p = JSON.parse(JSON.stringify(resolveProfile(pick(PROFILE_NAMES))));
  if (chance(0.3)) p.anonymous = chance(0.7);
  if (chance(0.15)) p.leftovers = pick(['warn', 'error', 'off']);
  if (chance(0.15)) p.leftoversAllow = pick(ALLOW);
  if (chance(0.1)) p.arxiv = chance(0.5);
  if (chance(0.1)) p.disclosure = pick(['required', 'recommended', 'off']);
  if (chance(0.1)) p.pageLimit = { max: pick([1, 2, 8, 9.5]) };
  if (chance(0.1)) {
    delete p.pageLimit;
    delete p.paper;
    delete p.anonymous;
    delete p.disclosure;
    delete p.arxiv;
    delete p.requiredSections;
    delete p.checklist;
    delete p.styleFiles;
    delete p.textBlock;
    delete p.deadline;
    delete p.year;
    delete p.anonymizedByClass;
  }
  if (chance(0.3) && styleContents.length) {
    p.styleFiles = styleContents.map(({ name, content }) => ({
      name,
      ...(chance(0.8)
        ? { sha256: pick([sha256Hex(content), sha256Hex(`${content}x`), '', undefined]) }
        : {}),
    }));
    if (chance(0.3)) p.styleFiles[0].sha256 = p.styleFiles[0].sha256?.toUpperCase();
  }
  return p;
};
const STYLE_CONTENTS = ['\\ProvidesPackage{x}\n', 'a\r\nb\r\n', 'a\nb\n', 'é', ''];
const styleCase = () => {
  const styles = Array.from({ length: 1 + int(2) }, (_, i) => ({
    name: `s${i}.sty`,
    content: pick(STYLE_CONTENTS),
  }));
  const files = Array.from({ length: int(4) }, () => {
    const s = pick(styles);
    const content = chance(0.5)
      ? s.content.replace(/\r\n/g, '\n')
      : pick([s.content, `${s.content}z`]);
    return { path: pick([s.name, `d/${s.name}`, `x${s.name}`, 'o.tex']), content };
  });
  return { styles, files };
};
const NOWS = [
  Date.UTC(2026, 11, 12),
  Date.UTC(2025, 5, 1),
  Date.UTC(2024, 0, 15),
  Date.UTC(2030, 0, 1),
];

function makeCase() {
  const base = () => ({
    facts: facts(),
    files: texFiles(),
    ...(chance(0.7) ? { owners: [...Array(int(3))].map(() => pick(OWNERS)) } : {}),
    ...(chance(0.8) ? { names: [...Array(int(4))].map(() => pick(NAMES)) } : {}),
  });
  switch (int(8)) {
    case 0:
      return { op: 'pdfpath', ...base() };
    case 1:
    case 2:
      return { op: 'git', ...base() };
    case 3:
      return { op: 'pdfauthor', ...base() };
    case 4:
      return { op: 'figname', ...base() };
    case 5:
      return { op: 'image', images: images() };
    case 6: {
      const { styles, files } = styleCase();
      return { op: 'stylefile', profile: profile(styles), files };
    }
    default: {
      const { styles, files } = styleCase();
      const c = base();
      return {
        op: 'venuecheck',
        profile: profile(styles),
        ...c,
        files:
          chance(0.3) && c.files
            ? [...c.files, ...files]
            : (c.files ?? (chance(0.5) ? files : undefined)),
        images: images(),
        ...(chance(0.5) ? { aux: '\\newlabel{end}{{1}{3}}\n' } : {}),
        now: pick(NOWS),
      };
    }
  }
}

const imagesOf = (c) =>
  c.images?.map(({ path, hex: h }) => ({ path, bytes: Uint8Array.from(Buffer.from(h, 'hex')) }));
const ctxOf = (c) => ({
  facts: c.facts,
  texFiles: c.files,
  repoOwners: c.owners,
  gitUserNames: c.names,
  images: imagesOf(c),
  aux: c.aux,
  now: c.now === undefined ? undefined : new Date(c.now),
});

function typescript(c) {
  switch (c.op) {
    case 'pdfpath':
      return pdfPathProblems(ctxOf(c));
    case 'git':
      return gitIdentityProblems(ctxOf(c));
    case 'pdfauthor':
      return pdfauthorSourceProblems(c.files ?? []);
    case 'figname':
      return figureFilenameProblems(ctxOf(c));
    case 'image':
      return imageMetadataProblems(ctxOf(c));
    case 'stylefile':
      return styleFileProblems(c.profile, c.files);
    default:
      return venueCheck(c.profile, ctxOf(c));
  }
}

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map((c) => JSON.parse(JSON.stringify(typescript(c) ?? null)));

if (capture) {
  const file = join(ROOT, 'tests/golden/venue-identity/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 600).map((input, i) => ({ input, output: expected[i] })),
      null,
      1,
    )}\n`,
  );
  console.log(`identity-fuzz: wrote 600 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`identity-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(sortKeys(expected[i]));
  const b = JSON.stringify(sortKeys(got[i]));
  if (a !== b) {
    console.error(
      `identity-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`identity-fuzz: ${cases.length} cases agree`);

function sortKeys(v) {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === 'object')
    return Object.fromEntries(
      Object.keys(v)
        .sort()
        .map((k) => [k, sortKeys(v[k])]),
    );
  return v;
}
