#!/usr/bin/env node
// Differential fuzzing and golden capture of the CLI's config and project modules
// (packages/cli/src/{config,project,safety,cache,gcc}.ts) against crates/overfull-cli
// (docs/design/rust-rewrite.md, phase 5): overfull.yml loading and its error messages, project
// discovery, the path and name validators, cache paths and GCC-style output.
//
//   cargo build --release -p overfull-cli --example config
//   node scripts/config-fuzz.mjs [--rounds 2000] [--seed 1]
//   node scripts/config-fuzz.mjs --capture   rewrite tests/golden/cli-config/cases.json
//   pnpm build && cargo build --release -p overfull-cli && node scripts/config-fuzz.mjs --doctor [--rounds 60]
//                                            compare `overfull doctor` (stub tools on PATH) with the Node.js CLI
//
// Each case is a folder of files plus one operation. Exits 1 on the first divergence. YAML syntax
// errors are compared as "invalid YAML" only: the Rust parser words them differently.

import { spawnSync } from 'node:child_process';
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { registerHooks } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

// The CLI sources import all of @overfull/core, which uses TypeScript parameter properties.
// Newer Node.js versions dropped the flag (they transform by default): then run as is.
if (
  process.allowedNodeEnvironmentFlags.has('--experimental-transform-types') &&
  !process.execArgv.includes('--experimental-transform-types')
) {
  const again = spawnSync(
    process.execPath,
    ['--experimental-transform-types', '--no-warnings', ...process.argv.slice(1)],
    { stdio: 'inherit' },
  );
  process.exit(again.status ?? 1);
}

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
registerHooks({
  resolve(specifier, context, nextResolve) {
    const alias = {
      '@overfull/core': 'packages/core/src/index.ts',
      '@overfull/core/text': 'packages/core/src/report/shared.ts',
    }[specifier];
    if (alias) return { url: pathToFileURL(join(ROOT, alias)).href, shortCircuit: true };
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
const src = (p) => import(pathToFileURL(join(ROOT, 'packages/cli/src', p)).href);
const config = await src('config.ts');
const project = await src('project.ts');
const safety = await src('safety.ts');
const cache = await src('cache.ts');
const gcc = await src('gcc.ts');
const { UsageError } = await src('io.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 2000);
let seed = arg('--seed', 1);
const capture = process.argv.includes('--capture');
const rnd = (n) => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return Math.floor((seed / 4294967296) * n);
};
const pick = (list) => list[rnd(list.length)];
const chance = (p) => rnd(1000) < p * 1000;

// ---------------------------------------------------------------------------------------------
// The TypeScript side

const wrap = (fn) => {
  try {
    return { ok: fn() };
  } catch (err) {
    return {
      error: {
        kind: err instanceof UsageError ? 'usage' : 'internal',
        message: err instanceof Error ? err.message : String(err),
      },
    };
  }
};
const dir = (root, rel) => (rel && rel !== '.' ? `${root}/${rel}` : root);

function runTs(c, root) {
  const cwd = dir(root, c.cwd);
  switch (c.op) {
    case 'load':
      return wrap(() => config.loadConfig(cwd, c.explicit, c.env ?? {}, { main: c.main }));
    case 'locate':
      return wrap(() => {
        const loc = config.locateProject(cwd, c.explicit);
        return {
          root: loc.root,
          above: loc.above,
          rebase: Object.fromEntries(c.paths.map((p) => [p, loc.rebase(p)])),
        };
      });
    case 'list':
      return wrap(() => project.listProjectFiles(root, { maxEntries: c.max ?? 20000 }));
    case 'detect':
      return wrap(() => project.detectMain(root, c.outputDirs ?? ['.']));
    case 'aux':
      return wrap(() => project.readAux(root, c.jobname, c.auxDir ?? '.'));
    case 'texFiles':
      return wrap(() => {
        const skipped = [];
        const files = project.readTexFiles(root, project.listFiles(root), skipped);
        return { files, skipped };
      });
    case 'images':
      return wrap(() =>
        project
          .readImages(root, project.listFiles(root), c.exclude ?? '')
          .map((i) => ({ path: i.path, size: i.bytes.length })),
      );
    case 'readIfExists':
      return wrap(() => project.readIfExists(dir(root, c.path)));
    case 'latexmkrc':
      return wrap(() => config.latexmkrcDirs(root));
    case 'safeJobname':
      return wrap(() => safety.safeJobname(c.value));
    case 'safeRelPath':
      return wrap(() => safety.safeRelPath(c.value, c.what));
    case 'safeImage':
      return wrap(() => safety.safeImage(c.value, c.where));
    case 'insideRoot':
      return wrap(() => safety.insideRoot(root, c.path, 'path'));
    case 'insideRootForWrite':
      return wrap(() => safety.insideRootForWrite(root, c.path, 'output'));
    case 'reportTarget':
      return wrap(() => safety.reportTarget(root, c.path, 'report'));
    case 'symlinkOnPath':
      return wrap(() => cache.symlinkOnPath(root, dir(root, c.file)));
    case 'refsCachePath':
      return wrap(() => cache.refsCachePath(root, c.mode, c.env ?? {}));
    case 'refsCacheMode':
      return wrap(() => cache.refsCacheMode(c.flag, c.env ?? {}));
    case 'userCacheDir':
      return wrap(() => cache.userCacheDir(c.env ?? {}, c.platform));
    case 'gcc':
      return wrap(() => gcc.formatGcc(c.report));
    default:
      throw new Error(`unknown op ${c.op}`);
  }
}

function materialize(files, root) {
  mkdirSync(root, { recursive: true });
  for (const [path, spec] of Object.entries(files ?? {})) {
    const full = `${root}/${path}`;
    mkdirSync(dirname(full), { recursive: true });
    if (typeof spec === 'string') writeFileSync(full, spec);
    else if (spec.symlink !== undefined) symlinkSync(spec.symlink, full);
    else if (spec.fifo) spawnSync('mkfifo', [full]);
    else mkdirSync(full, { recursive: true });
  }
}

/** Comparable text: the root replaced, `undefined` as null, YAML syntax errors cut short. */
function normalize(result, root) {
  let text = JSON.stringify(result, (_, v) => (v === undefined ? null : v));
  text = text.split(JSON.stringify(root).slice(1, -1)).join('$ROOT');
  const value = JSON.parse(text);
  const m = value.error?.message;
  if (typeof m === 'string' && m.includes('invalid YAML:'))
    value.error.message = m.slice(0, m.indexOf('invalid YAML:') + 'invalid YAML:'.length);
  if (value.error?.kind === 'internal') value.error = { kind: 'internal' };
  return value;
}

// ---------------------------------------------------------------------------------------------
// Case generation

const VENUES = [
  'neurips-2025',
  'acm-sigconf',
  'acl-rolling-review',
  'aaai-2027',
  'aistats-2027',
  'nope',
  'Generic',
];
const scalar = () =>
  pick([
    'x',
    'a4',
    'letter',
    'any',
    'true',
    'false',
    'yes',
    'null',
    '~',
    '1',
    '0',
    '-3',
    '9',
    '1.5',
    '0x1F',
    '1e3',
    '010',
    '',
    'warn',
    'error',
    'off',
    'required',
    'recommended',
    'check',
    'ignore',
    'user',
    'project',
  ]);
const anyValue = (depth = 0) => {
  const k = rnd(depth > 1 ? 6 : 8);
  if (k === 0) return null;
  if (k === 1) return chance(0.5);
  if (k === 2) return pick([0, 1, 5, 9, 12, -1, 2.5, 100, 3000]);
  if (k <= 4) return scalar();
  if (k === 5) return [scalar()];
  if (k === 6) return Array.from({ length: rnd(3) }, () => anyValue(depth + 1));
  return Object.fromEntries(Array.from({ length: rnd(3) }, () => [scalar(), anyValue(depth + 1)]));
};
/** A value that is usually valid for its key, sometimes not. */
let validity = 0.7;
const mostly = (good, p = validity) => (chance(p) ? pick(good) : anyValue());

const venueObject = () => {
  const o = {};
  const set = (k, v) => {
    if (chance(0.35)) o[k] = v;
  };
  set(
    'pageLimit',
    mostly([
      9,
      { max: 8 },
      { max: 6, endLabel: 'overfull:main-end' },
      { max: 0 },
      { max: 7, endLabel: 5 },
    ]),
  );
  set('paper', mostly(['a4', 'letter', 'any']));
  set('anonymous', mostly([true, false]));
  set('arxiv', mostly([true, false]));
  set('disclosure', mostly(['required', 'recommended', 'off']));
  set('accessibility', mostly(['required', 'recommended', 'off']));
  set('reviewRecords', mostly(['ignore', 'check']));
  set('leftovers', mostly(['warn', 'error', 'off']));
  set(
    'leftoversAllow',
    mostly([['\\todo'], ['XXX', '\\fixme'], [], ['a b'], ['\\']].concat([['x'.repeat(61)]])),
  );
  set(
    'figures',
    mostly([
      { minDpi: 300 },
      { minTextPt: 6, severity: 'error' },
      { severity: 'off' },
      { minDpi: 0 },
      { minDpi: 5000 },
      { bogus: 1 },
      {},
    ]),
  );
  set('checks', mostly([['build', 'venue'], 'output', ['references'], ['nope']]));
  set('name', mostly(['My venue', 5, null]));
  set('description', mostly(['A description', '']));
  set('extends', mostly(['generic', 'paper', 'arxiv', 'neurips-2025', 'nope', '']));
  if (chance(0.08)) o[pick(['pagelimit', 'papper', 'figure', 'unknown', 'leftover'])] = anyValue();
  return o;
};

const referencesObject = () => {
  const o = {};
  if (chance(0.4)) o.mailto = mostly(['me@example.org', '', 5]);
  if (chance(0.4)) o.ignore = mostly(['10.1/x', ['a', 'b'], [], [1], 5]);
  if (chance(0.4)) o.cache = mostly(['user', 'project', 'x']);
  if (chance(0.4)) o.requireCite = mostly([true, false]);
  if (chance(0.4)) o.reportUncited = mostly([true, false]);
  if (chance(0.06)) o[pick(['mailTo', 'cash', 'ignor', 'zzz'])] = anyValue();
  return o;
};

const buildObject = () => {
  const o = {};
  if (chance(0.5)) o.engine = mostly(['auto', 'local', 'docker', 'podman']);
  if (chance(0.5))
    o.image = mostly([
      'ghcr.io/amet13/overfull:4-slim',
      'overfull:dev',
      'localhost:5000/a/b:tag',
      '-x',
      'UPPER/case',
      'a@sha256:' + 'a'.repeat(64),
      '',
      'a b',
    ]);
  if (chance(0.5)) o.outDir = mostly(['out', 'build/', './out', '.', './', '../x', 'a b', '-x', 5]);
  if (chance(0.06)) o[pick(['outdir', 'enigne', 'imge'])] = anyValue();
  return o;
};

function configObject() {
  const o = {};
  const set = (k, v) => {
    if (chance(0.4)) o[k] = v;
  };
  set(
    'main',
    mostly([
      'main.tex',
      'paper.tex',
      'sub/doc.tex',
      '../x.tex',
      '-x.tex',
      'a b.tex',
      '',
      'doc\\x.tex',
    ]),
  );
  set('jobname', mostly(['job', 'my.job', 'a b', '../j', '-j', '', 'x/y']));
  set('bib', mostly(['refs.bib', ['a.bib', 'b.bib'], [], ['x y'], '']));
  set(
    'profile',
    chance(0.75)
      ? mostly(['generic', 'paper', 'thesis', 'arxiv', 'double-blind', ...VENUES])
      : venueObject(),
  );
  set('checks', mostly([['build'], ['build', 'venue'], 'output', ['bogus'], []]));
  set('references', mostly([{}, referencesObject()], 0.9));
  set('venue', chance(0.85) ? venueObject() : anyValue());
  set('build', mostly([{}, buildObject()], 0.9));
  if (chance(0.1))
    o[pick(['mian', 'profil', 'bibb', 'check', 'jobnam', 'venues', 'zzz'])] = anyValue();
  return o;
}

/** YAML text for a value: JSON, or block style with plain scalars where it is safe. */
function toYaml(v, indent = 0) {
  const pad = ' '.repeat(indent);
  const plain = (s) =>
    typeof s === 'string' &&
    /^[A-Za-z][A-Za-z0-9_.@/-]*$/.test(s) &&
    !/^(true|false|null|yes|no|on|off|y|n|~)$/i.test(s);
  const inline = (x) => (plain(x) && chance(0.6) ? x : JSON.stringify(x));
  if (v === null || typeof v !== 'object') return inline(v);
  if (Array.isArray(v)) {
    if (v.length === 0 || chance(0.4)) return JSON.stringify(v);
    return v.map((x) => `\n${pad}- ${toYaml(x, indent + 2)}`).join('');
  }
  const entries = Object.entries(v);
  if (entries.length === 0 || chance(0.15)) return JSON.stringify(v);
  return entries
    .map(([k, x]) => {
      const key = plain(k) ? k : JSON.stringify(k);
      const body = toYaml(x, indent + 2);
      const nested =
        typeof x === 'object' && x !== null && !body.startsWith('{') && !body.startsWith('[');
      return `\n${pad}${key}:${nested ? '' : ' '}${body}`;
    })
    .join('');
}
const yamlDoc = (o) => {
  const body = toYaml(o).replace(/^\n/, '');
  return chance(0.1) ? `# config\n${body}\n` : `${body}\n`;
};

const GARBAGE = [
  'main: [',
  'a: b: c',
  'main: "unterminated',
  '- a\n- b\n',
  'just text',
  '123',
  'main: a\nmain: b\n',
  '---\nmain: a\n---\nmain: b\n',
  'main: &x a\njobname: *x\n',
  'main: *nope\n',
  '\tmain: a\n',
  'main:\n  - a\n b: c\n',
  '',
  '# only a comment\n',
  'null\n',
  '~\n',
  '[]\n',
  'main: !!str 5\n',
  '1: a\n2: b\n',
  '"main": x.tex\n',
];

const QUIRKS = [
  'main: x.tex # comment\njobname: "j"\n',
  'venue:\n  anonymous: yes\n',
  'venue:\n  anonymous: True\n  arxiv: FALSE\n',
  'venue:\n  pageLimit: 0x9\n',
  'venue:\n  pageLimit: 9.5\n',
  'venue:\n  pageLimit: 1e1\n',
  'venue:\n  pageLimit: +9\n',
  'venue:\n  pageLimit: 0o11\n',
  'venue:\n  pageLimit: .5\n',
  'venue:\n  pageLimit: -0\n',
  'venue:\n  pageLimit: 12345678901234567890\n',
  'bib: [a.bib, b.bib,]\n',
  'bib:\n  - a.bib\n  -   b.bib\n',
  "main: 'it''s.tex'\n",
  'main: |\n  x.tex\n',
  'main: >-\n  x\n  .tex\n',
  'main: "x\\x2e" \n',
  'main: x.tex\r\njobname: j\r\n',
  '\ufeffmain: x.tex\n',
  '---\nmain: x.tex\n...\n',
  '--- # c\nmain: x.tex\n',
  'a: &a [build, venue]\nchecks: *a\n',
  'x: &a {pageLimit: 9}\nvenue: *a\n',
  'defaults: &d {engine: local}\nbuild:\n  <<: *d\n',
  'checks: !!seq [build]\n',
  'main: !!str x.tex\n',
  'profile: 5\n',
  'profile: [paper]\n',
  'profile:\n  extends: paper\n  name: Mine\n  description: ~\n',
  'profile: {extends: arxiv, pageLimit: {max: 6}}\nvenue: {leftovers: error}\n',
  'venue:\n  paper: a4\n  paper: letter\n',
  'venue: ~\n',
  'venue: {}\n',
  'references: ~\nbuild: ~\n',
  'references:\n  ignore: ~\n',
  'references:\n  cache: ~\n  mailto: ~\n',
  'build:\n  engine: ~\n  image: ~\n',
  'build:\n  outDir: ~\n',
  'build:\n  outDir: out\n  image: "overfull:dev"\n',
  'checks: ~\n',
  'bib: ~\n',
  'jobname: ~\n',
  'main: ~\n',
  '2: x\n1: y\nzzz: 1\n',
  'null: 1\n',
  'true: 1\n',
  'venue:\n  3: x\n  1: y\n',
  'main: x.tex\n  jobname: y\n',
  'main:   x.tex   \n',
  'main: "x.tex\n',
  'checks: [build,\n  venue]\n',
  '{main: x.tex}\n',
  '{main: x.tex, jobname: j, bib: [a.bib]}\n',
  '[main]\n',
  'main: x.tex\n- a\n',
  'main: yes\n',
  'main: 5\n',
  'jobname: 007\n',
  'jobname: 1.50\n',
  'jobname: 1e3\n',
  'jobname: 0x1f\n',
  'jobname: true\n',
  'jobname: .nan\n',
  'jobname: x # y\n',
  'jobname: x#y\n',
  'main: ü.tex\n',
  'main: "ü.tex"\n',
  'main: \u{1F600}.tex\n',
];

const TEX = (extra = '') =>
  `\\documentclass{article}\n${extra}\\begin{document}\nx\n\\end{document}\n`;

function projectFiles() {
  const f = {};
  if (chance(0.6))
    f['main.tex'] = TEX(
      pick([
        '',
        '\\bibliography{refs,extra}\n',
        '\\addbibresource[x=y]{lib.bib}\n',
        '% \\bibliography{no}\n',
        '\\bibliography{sub/a.bib}\n',
      ]),
    );
  if (chance(0.3)) f['paper.tex'] = TEX();
  if (chance(0.25)) f['thesis.tex'] = TEX('% comment\n');
  if (chance(0.2)) f['notes.tex'] = '\\section{x}\n';
  if (chance(0.15)) f['sub/doc.tex'] = TEX();
  if (chance(0.2)) f['paper.pdf'] = 'x';
  if (chance(0.15)) f['thesis.log'] = 'x';
  if (chance(0.2)) f['out/thesis.pdf'] = 'x';
  if (chance(0.15)) f['main-diff1a2b3c.tex'] = TEX();
  if (chance(0.5)) f['refs.bib'] = '@article{a,}\n';
  if (chance(0.3)) f['b.bib'] = '@article{b,}\n';
  if (chance(0.2)) f['Z.bib'] = '';
  if (chance(0.2)) f['sub/a.bib'] = '';
  if (chance(0.3))
    f['.latexmkrc'] = pick([
      "$out_dir = 'build';\n",
      '$out_dir = "out"; $aux_dir = "aux";\n',
      "# $out_dir = 'no';\n$jobname = 'jj';\n",
      "$out_dir = '/abs';\n",
      "$out_dir = '../up';\n",
      "$jobname = '-bad';\n",
      "$aux_dir='a b';\n",
      '$out_dir = $ENV{X};\n',
      "$out_dir = 'x#y'; # note\n",
    ]);
  if (chance(0.1)) f['latexmkrc'] = "$out_dir = 'rc';\n";
  if (chance(0.15)) f['.git/HEAD'] = 'ref: x\n';
  if (chance(0.1)) f['node_modules/x/y.tex'] = TEX();
  if (chance(0.1)) f['figs/a.png'] = 'png';
  if (chance(0.1)) f['figs/b.JPG'] = 'jpg';
  if (chance(0.1)) f['.hidden/x.tex'] = TEX();
  if (chance(0.05)) f['venv/pyvenv.cfg'] = '';
  if (chance(0.05)) f['venv/lib.tex'] = TEX();
  if (chance(0.08)) f['link.tex'] = { symlink: 'main.tex' };
  if (chance(0.08)) f['out.tex'] = { symlink: '/etc/hostname' };
  if (chance(0.06)) f['dir.tex'] = { dir: true };
  if (chance(0.05)) f['pipe.sty'] = { fifo: true };
  if (chance(0.05)) f['bad.sty'] = '\u00ff\u00fe\n';
  if (chance(0.1)) f['ünï.tex'] = TEX();
  return f;
}

function loadCase() {
  validity = pick([0.7, 0.95, 0.99, 0.99]);
  const files = projectFiles();
  const mode = rnd(10);
  const name = pick(['overfull.yml', 'overfull.yml', 'overfull.yaml']);
  const text = mode === 0 ? pick(GARBAGE) : mode === 1 ? pick(QUIRKS) : yamlDoc(configObject());
  if (chance(0.85)) files[name] = text;
  if (chance(0.06)) files['overfull.yaml'] = yamlDoc(configObject());
  if (chance(0.1)) files['conf/custom.yml'] = yamlDoc(configObject());
  if (chance(0.1)) files['sub/.keep'] = '';
  const c = { op: 'load', files };
  if (chance(0.15)) c.cwd = 'sub';
  if (chance(0.12)) c.explicit = pick(['conf/custom.yml', 'missing.yml', 'overfull.yml', '']);
  if (chance(0.15))
    c.main = pick(['main.tex', 'paper.tex', 'nope.tex', '-x', 'sub/doc.tex', '../x']);
  const env = {};
  if (chance(0.15)) env.OVERFULL_MAILTO = pick(['env@example.org', '']);
  if (chance(0.15)) env.OVERFULL_IMAGE = pick(['overfull:dev', 'Bad Image', '']);
  if (Object.keys(env).length) c.env = env;
  return c;
}

const WEIRD = [
  '',
  'a',
  'a.tex',
  'a/b.tex',
  '-a',
  'a/-b',
  '../a',
  'a/../b',
  'a b',
  'a\\b',
  'a\\..\\b',
  '/abs',
  'ünï',
  'a\nb',
  'a$b',
  '.',
  '..',
  './a',
  'a/',
  'x'.repeat(40),
];
const IMAGES = [
  'ghcr.io/amet13/overfull:4-slim',
  'overfull:dev',
  'a',
  'A',
  '-a',
  'a/b/c',
  'a:b',
  'a:5000/b',
  'localhost:5000/a:t',
  'a@sha256:' + 'f'.repeat(64),
  'a@sha256:' + 'f'.repeat(63),
  'a__b',
  'a--b',
  'a_',
  'a..b',
  'a b',
  '',
  'host.example/a/b:1.2-x_y',
  'a:' + 'x'.repeat(128),
];

function toolCase() {
  const files = projectFiles();
  const kind = rnd(14);
  const base = { files };
  switch (kind) {
    case 0:
      return { ...base, op: 'safeJobname', value: pick(WEIRD) };
    case 1:
      return {
        ...base,
        op: 'safeRelPath',
        value: pick(WEIRD),
        what: pick(['main file', 'output directory']),
      };
    case 2:
      return {
        ...base,
        op: 'safeImage',
        value: pick(IMAGES),
        where: pick(['image', 'build.image in overfull.yml']),
      };
    case 3:
    case 4: {
      files.link = { symlink: pick(['/tmp', '..', 'sub', 'main.tex', 'missing']) };
      files['sub/in'] = { symlink: pick(['../main.tex', '/etc', '.']) };
      return {
        ...base,
        op: pick(['insideRoot', 'insideRootForWrite']),
        path: pick([
          'a',
          'main.tex',
          '..',
          '../a',
          '/etc/passwd',
          'link',
          'link/x',
          'sub/in',
          'sub/in/x',
          'a/../../b',
          'new/dir/file',
          'ünï',
          'missing/x',
        ]),
      };
    }
    case 5:
      files['rep/link.json'] = { symlink: pick(['/tmp/x', 'real.json', 'missing']) };
      return {
        ...base,
        op: 'reportTarget',
        path: pick([
          'r.json',
          'rep/link.json',
          'rep/new.sarif',
          '/tmp/overfull-x.json',
          '../r.json',
          '/etc/x',
          'a/../r.json',
        ]),
      };
    case 6:
      return {
        ...base,
        op: 'detect',
        outputDirs: pick([['.'], ['.', 'out'], ['.', 'out', 'aux']]),
      };
    case 7:
      files['main.aux'] = pick([
        '\\@input{ch1.aux}\n\\@input{../x.aux}\n',
        'plain\n',
        '\\@input{sub/ch.aux}',
      ]);
      files['ch1.aux'] = 'chapter\n';
      files['sub/ch.aux'] = 'sub\n';
      files['dir.aux'] = { dir: true };
      return {
        ...base,
        op: 'aux',
        jobname: pick(['main', 'dir', 'paper', '../main']),
        auxDir: pick(['.', 'sub', 'missing', '..']),
      };
    case 8:
      return { ...base, op: 'list', max: pick([3, 5, 12, 20000]) };
    case 9:
      return { ...base, op: 'texFiles' };
    case 10:
      return { ...base, op: 'images', exclude: pick(['', 'figs/a.png']) };
    case 11:
      return { ...base, op: 'latexmkrc' };
    case 12: {
      files['a/b/c'] = '';
      files.lnk = { symlink: 'a' };
      files.lnk2 = { symlink: 'missing' };
      return {
        ...base,
        op: 'symlinkOnPath',
        file: pick(['a/b/c', 'lnk/b/c', 'lnk2', 'missing/x']),
      };
    }
    default:
      return {
        ...base,
        op: 'readIfExists',
        path: pick(['main.tex', 'dir.tex', 'pipe.sty', 'missing', 'sub', 'ünï.tex']),
      };
  }
}

function pureCase() {
  const env = {};
  for (const k of ['HOME', 'USERPROFILE', 'XDG_CACHE_HOME', 'LOCALAPPDATA', 'OVERFULL_REFS_CACHE'])
    if (chance(0.5))
      env[k] = pick(['/home/u', '', 'C:\\Users\\u', '/x/', ' Project ', 'project', 'USER']);
  switch (rnd(6)) {
    case 0:
      return { op: 'refsCacheMode', flag: pick([true, false, undefined]), env, files: {} };
    case 1:
      return {
        op: 'userCacheDir',
        env: { HOME: '/home/u', ...env },
        platform: pick(['linux', 'win32']),
        files: {},
      };
    case 2:
      return { op: 'refsCachePath', mode: 'project', env, files: {} };
    case 3:
      return {
        op: 'refsCachePath',
        mode: 'user',
        env: { HOME: '/home/u', ...env },
        files: { 'a.tex': '' },
      };
    case 4:
      return {
        op: 'locate',
        files: { 'overfull.yml': 'main: a.tex\n', 'sub/deep/x.tex': '', '.git/HEAD': '' },
        cwd: pick(['sub', 'sub/deep', '.']),
        explicit: pick([undefined, undefined, 'x.yml']),
        paths: ['a.tex', 'sub/x.tex', '../x', '.', '', '/abs/p', 'sub/..'],
      };
    default:
      return gccCase();
  }
}

function gccCase() {
  const problem = () => ({
    rule: pick(['overfull-hbox', 'undefined-reference', 'a-b']),
    check: pick(['build', 'output', 'references', 'accessibility', 'venue']),
    severity: pick(['error', 'warning', 'info']),
    message: pick(['Overfull \\hbox (3pt)', 'multi\nline `x`', 'a\u001b[31mred', 'tab\there']),
    ...(chance(0.7)
      ? {
          location: {
            ...(chance(0.7) ? { file: pick(['a.tex', 'sub/b.tex', 'x\ny.tex']) } : {}),
            ...(chance(0.6) ? { line: 1 + rnd(50) } : {}),
            ...(chance(0.4) ? { page: rnd(5) } : {}),
          },
        }
      : {}),
  });
  const checks = ['build', 'output', 'references', 'accessibility', 'venue'].map((check) => ({
    check,
    status: 'warn',
    problems: Array.from({ length: rnd(3) }, problem).map((p) => ({ ...p, check })),
  }));
  return {
    op: 'gcc',
    files: {},
    report: { tool: 'overfull', version: '4.3.0', status: 'warn', checks },
  };
}

function randomCase() {
  const k = rnd(10);
  if (k < 5) return loadCase();
  if (k < 8) return toolCase();
  return pureCase();
}

// ---------------------------------------------------------------------------------------------
// Curated cases (golden only)

const curated = () => {
  const yml = (text, extra = {}) => ({
    op: 'load',
    files: { 'overfull.yml': text, 'main.tex': TEX(), ...extra },
  });
  return [
    { op: 'load', files: {} },
    { op: 'load', files: { 'main.tex': TEX('\\bibliography{refs}\n'), 'refs.bib': '' } },
    yml('main: paper.tex\nprofile: neurips-2025\n', { 'paper.tex': TEX() }),
    yml('mian: x\n'),
    yml('profile: nope\n'),
    yml('build:\n  engine: podman\n'),
    yml('venue:\n  pageLimt: 9\n'),
    yml('venue:\n  pageLimit: 9\n  figures: { minDpi: 300 }\n  leftoversAllow: ["\\\\todo"]\n'),
    yml('checks: [build, bogus]\n'),
    yml('main: [\n'),
    yml('main: x.tex\nmain: y.tex\n'),
    yml('- a\n- b\n'),
    yml('profile:\n  extends: arxiv\n  pageLimit: { max: 6, endLabel: overfull:main-end }\n'),
    {
      op: 'load',
      files: { 'overfull.yml': 'jobname: out\n', 'a.tex': TEX(), 'b.tex': TEX(), 'b.pdf': '' },
    },
    { op: 'load', files: { 'a.tex': TEX(), 'b.tex': TEX() } },
    { op: 'load', files: { 'overfull.yml': 'main: nope.tex\n', 'sub/x': '' }, cwd: 'sub' },
    { op: 'safeJobname', files: {}, value: '../x' },
    { op: 'safeImage', files: {}, value: '-x', where: 'image' },
    { op: 'insideRoot', files: { link: { symlink: '/tmp' } }, path: 'link/x' },
    { op: 'gcc', files: {}, report: gccCase().report },
  ];
};

// ---------------------------------------------------------------------------------------------
// Running

const base = mkdtempSync(join(realpathSync(tmpdir()), 'overfull-config-fuzz-'));
process.on('exit', () => rmSync(base, { recursive: true, force: true }));

function expectedOf(c, n) {
  const root = join(base, `ts-${n}`);
  materialize(c.files, root);
  const result = normalize(runTs(c, root), root);
  rmSync(root, { recursive: true, force: true });
  return result;
}

const stripFiles = (c) => {
  const { files, ...rest } = c;
  return rest;
};

if (process.argv.includes('--doctor')) {
  doctorDifferential();
  process.exit(0);
}

if (capture) {
  seed = 20261212;
  const cases = [...curated(), ...Array.from({ length: 900 }, randomCase)];
  const out = cases
    .map((c, n) => ({ files: c.files ?? {}, case: stripFiles(c), expected: expectedOf(c, n) }))
    // The user cache path hashes the folder, which differs per run.
    .filter(
      (o) => !arrayEnum(o.expected) && !(o.case.op === 'refsCachePath' && o.case.mode === 'user'),
    )
    .slice(0, 760);
  const file = join(ROOT, 'tests/golden/cli-config/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(out, null, 1)}\n`);
  const errors = out.filter((o) => o.expected.error).length;
  console.log(`wrote ${out.length} cases (${errors} errors) to tests/golden/cli-config/cases.json`);
  process.exit(0);
}

const bin = join(ROOT, 'target/release/examples/config');
const cases = Array.from({ length: rounds }, randomCase);
const input = cases.map((c) => JSON.stringify(c)).join('\n');
const run = spawnSync(bin, [base], { input, encoding: 'utf8', maxBuffer: 1 << 30 });
if (run.status !== 0) {
  console.error(run.stderr || `exit ${run.status}`);
  process.exit(1);
}
const lines = run.stdout.split('\n');
let bad = 0;
let skipped = 0;
for (const [n, c] of cases.entries()) {
  const want = expectedOf(c, n);
  if (arrayEnum(want)) {
    skipped++;
    continue;
  }
  // The Rust example ran the case in the same folder name; it is replaced by $ROOT as well.
  const root = join(base, `ts-${n}`);
  const got = JSON.parse(lines[n].split(JSON.stringify(root).slice(1, -1)).join('$ROOT'));
  const g = JSON.stringify(sortKeys(fixRust(got)));
  const w = JSON.stringify(sortKeys(want));
  if (g !== w) {
    console.error(`DIVERGENCE at case ${n}\n${JSON.stringify(c)}\n rust: ${g}\n node: ${w}`);
    if (++bad >= 3) process.exit(1);
  }
}
if (bad) process.exit(1);
console.log(
  `${rounds - skipped} cases agree (${skipped} skipped: a list where a word is expected)`,
);

/** The TypeScript keeps `paper: [a4]` as given (String([a4]) passes its check); the Rust profile cannot. */
function arrayEnum(result) {
  const venue = result.ok?.venue ?? {};
  return (
    ['paper', 'disclosure', 'accessibility', 'reviewRecords', 'leftovers'].some((k) =>
      Array.isArray(venue[k]),
    ) || Array.isArray(venue.figures?.severity)
  );
}

function fixRust(v) {
  const m = v.error?.message;
  if (typeof m === 'string' && m.includes('invalid YAML:'))
    v.error.message = m.slice(0, m.indexOf('invalid YAML:') + 'invalid YAML:'.length);
  if (v.error?.kind === 'internal') v.error = { kind: 'internal' };
  return v;
}

function sortKeys(v) {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === 'object')
    return Object.fromEntries(
      Object.keys(v)
        .sort()
        .filter((k) => v[k] !== null)
        .map((k) => [k, sortKeys(v[k])]),
    );
  return v;
}

// ---------------------------------------------------------------------------------------------
// `overfull doctor`

function doctorDifferential() {
  const ref = [process.execPath, join(ROOT, 'packages/cli/dist/bin.js')];
  const rust = [process.env.OVERFULL_BIN || join(ROOT, 'target/release/overfull')];
  const tools = {
    latexmk: pick([
      'echo "Latexmk, John Collins, 1 Jan 2025. Version 4.86"',
      'echo "something else entirely"',
      'echo',
    ]),
    lualatex: pick([
      'echo "This is LuaHBTeX, Version 1.18.0 (TeX Live 2024)"; echo more',
      'printf "This is LuaTeX, Version 1.10.0\\r\\nx\\n"',
      'echo nothing',
    ]),
    biber: 'echo "biber version: 2.20"',
    pdftoppm: 'echo "pdftoppm version 24.02.0" >&2; echo Copyright >&2',
    pdffonts: 'echo "pdffonts version 24.02.0" >&2',
    verapdf: pick([
      'echo "veraPDF 1.26.2"',
      'echo "x".repeat',
      'echo "a very long first line that goes on and on and on and on and on and on and on"',
    ]),
    'latexdiff-vc': pick(['echo "latexdiff-vc 1.3.4"', 'echo "1.2"']),
    git: pick(['echo "git version 2.43.0"', 'echo "git version 2.43.0.windows.1"']),
  };
  let bad = 0;
  for (let n = 0; n < rounds; n++) {
    const dirA = join(base, `doctor-${n}`);
    const bin = join(dirA, 'bin');
    mkdirSync(bin, { recursive: true });
    for (const [name, body] of Object.entries(tools)) {
      if (!chance(0.7)) continue;
      writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`);
      chmodSync(join(bin, name), 0o755);
    }
    const dockerMode = pick([
      'none',
      'none',
      'off',
      'down',
      'local',
      'remote',
      'unavailable',
      'unknown',
    ]);
    if (!['none', 'off'].includes(dockerMode)) {
      const script = {
        down: 'exit 1',
        local: 'exit 0',
        remote: 'if [ "$1" = image ]; then exit 1; fi; exit 0',
        unavailable: 'if [ "$1" = info ]; then exit 0; fi; echo "manifest unknown" >&2; exit 1',
        unknown: 'if [ "$1" = info ]; then exit 0; fi; echo "weird" >&2; exit 1',
      }[dockerMode];
      writeFileSync(join(bin, 'docker'), `#!/bin/sh\n${script}\n`);
      chmodSync(join(bin, 'docker'), 0o755);
    }
    const project = join(dirA, 'project');
    mkdirSync(join(project, 'sub'), { recursive: true });
    const cfg = pick([
      undefined,
      'main: paper.tex\n',
      'profile: neurips-2025\nbuild:\n  image: overfull:dev\n',
      'mian: x\n',
      'venue:\n  pageLimit: 9\n',
      'checks: [bogus]\n',
    ]);
    if (cfg !== undefined) writeFileSync(join(project, 'overfull.yml'), cfg);
    if (chance(0.5)) writeFileSync(join(project, 'paper.tex'), TEX());
    const cwd = chance(0.3) ? join(project, 'sub') : project;
    const args = [
      'doctor',
      ...pick([[], ['--json'], ['--json'], ['--config', 'nope.yml'], ['--config', 'overfull.yml']]),
    ];
    const env = {
      PATH: bin,
      HOME: dirA,
      ...(dockerMode === 'off' ? { OVERFULL_NO_DOCKER: '1' } : {}),
      NO_COLOR: '1',
    };
    const go = (cmd) => {
      const r = spawnSync(cmd[0], [...cmd.slice(1), ...args], {
        cwd,
        env,
        encoding: 'utf8',
        timeout: 120000,
      });
      return { status: r.status, out: doctorNormalize(r.stdout, dirA), err: r.stderr };
    };
    const want = go(ref);
    const got = go(rust);
    if (JSON.stringify(want) !== JSON.stringify(got)) {
      console.error(
        `DIVERGENCE in doctor case ${n}: ${args.join(' ')} cwd=${cwd} docker=${dockerMode} config=${JSON.stringify(cfg)}`,
      );
      console.error(` rust: ${JSON.stringify(got)}\n node: ${JSON.stringify(want)}`);
      if (++bad >= 3) process.exit(1);
    }
  }
  if (bad) process.exit(1);
  console.log(`${rounds} doctor runs agree`);
}

/** Without the `node` line (the Rust binary has none) and the network probe (it varies). */
function doctorNormalize(out, dirA) {
  const text = out.split(dirA).join('$DIR');
  try {
    const json = JSON.parse(text);
    json.items = json.items.filter((i) => i.name !== 'node' && i.name !== 'api.crossref.org');
    json.version = '';
    return JSON.stringify(sortKeys(json));
  } catch {
    return text
      .split('\n')
      .filter((l) => !/^ {2}. (node|api\.crossref\.org) /.test(l))
      .join('\n');
  }
}
