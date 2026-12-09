#!/usr/bin/env node
// Differential fuzzing of venue profile resolution and venue guessing: compares the
// TypeScript (packages/core/src/venue/profiles.ts, styles.ts) with the Rust crate
// `overfull-venue` (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-venue --example venue
//   node scripts/venue-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/venue-fuzz.mjs --capture   rewrite tests/golden/venue/{cases,profiles}.json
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
const { resolveProfile, builtinProfiles } = await import('../packages/core/src/venue/profiles.ts');
const { guessVenue, documentClassName, profilesForStyleFile } = await import(
  '../packages/core/src/venue/styles.ts'
);
const { venueProfileData } = await import('../packages/core/src/venue/venues.generated.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 500);
const capture = process.argv.includes('--capture');
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const chance = (p) => random() < p;
const bin = join(ROOT, 'target/release/examples/venue');

const VENUES = Object.keys(venueProfileData);
const BUILTINS = Object.keys(builtinProfiles);
const NAMES = [...BUILTINS, ...VENUES, 'nope', '', 'constructor', '__proto__', 'Generic', 'ünï'];
const STYLE_FILES = Object.values(venueProfileData).flatMap((p) =>
  (p.styleFiles ?? []).map((f) => f.name),
);
const TEXTS = ['', ' ', 'x', 'Ünï codé', 'a\nb', 'İstanbul', 'overfull:main-end', '日本語', '😀 x'];
const pickText = () => pick(TEXTS);

function inline() {
  const p = {};
  if (chance(0.5)) p.extends = pick(NAMES);
  if (chance(0.4)) p.id = pick(NAMES);
  if (chance(0.3)) p.name = pickText();
  if (chance(0.3)) p.description = pickText();
  if (chance(0.4)) {
    p.pageLimit = {};
    if (chance(0.6)) p.pageLimit.max = pick([1, 8, 9, 10.5, 0, 100]);
    if (chance(0.4)) p.pageLimit.endLabel = pickText();
    if (chance(0.3)) p.pageLimit.counts = pickText();
    if (chance(0.3)) p.pageLimit.excludes = Array.from({ length: int(3) }, pickText);
  }
  if (chance(0.3)) p.paper = pick(['a4', 'letter', 'any']);
  if (chance(0.2)) p.anonymous = chance(0.5);
  if (chance(0.3)) p.disclosure = pick(['required', 'recommended', 'off']);
  if (chance(0.3)) p.accessibility = pick(['required', 'recommended', 'off']);
  if (chance(0.2)) p.arxiv = chance(0.5);
  if (chance(0.2))
    p.requiredSections = Array.from({ length: int(3) }, () => {
      const s = { title: pickText(), match: pick(['limitations', '^ethic', pickText()]) };
      if (chance(0.5)) s.level = pick(['required', 'recommended']);
      if (chance(0.4)) s.note = pickText();
      return s;
    });
  if (chance(0.2)) p.checklist = { title: pickText(), match: pickText() };
  if (chance(0.2)) p.reviewRecords = pick(['check', 'ignore']);
  if (chance(0.2)) p.leftoversAllow = Array.from({ length: int(3) }, pickText);
  if (chance(0.2)) p.leftovers = pick(['warn', 'error', 'off']);
  if (chance(0.2))
    p.checks = Array.from({ length: int(4) }, () => pick(['build', 'venue', 'output']));
  if (chance(0.2)) p.year = pick([2026, 2027, 'rolling', 1999]);
  if (chance(0.2)) p.source = Array.from({ length: int(3) }, () => 'https://example.org/x');
  if (chance(0.2)) p.checkedOn = '2026-11-10';
  if (chance(0.2)) p.deadline = '2026-05-06';
  if (chance(0.2))
    p.styleFiles = [{ name: pick(STYLE_FILES), ...(chance(0.5) ? { sha256: 'ab' } : {}) }];
  if (chance(0.2))
    p.textBlock = {
      widthMm: pick([139.7, 177.8, 100]),
      ...(chance(0.4) ? { leftMm: 20, topMm: 25.4 } : {}),
    };
  if (chance(0.2))
    p.anonymizedByClass = {
      package: pickText(),
      ...(chance(0.5) ? { withOptions: ['review'] } : {}),
    };
  if (chance(0.2)) p.notes = pickText();
  return p;
}

const PACKAGES = ['amsmath', 'graphicx', 'hyperref', ' tikz ', '', 'a,b', 'x, y ,z', 'ünï'];
function sources() {
  const parts = [];
  for (let i = int(5); i > 0; i--) {
    const sty = pick(STYLE_FILES).replace(/\.\w+$/, '');
    const pkg = chance(0.5) ? sty : pick(PACKAGES);
    const cmd = pick(['usepackage', 'RequirePackage', 'usepackage', 'input']);
    const opt = pick(['', '', '[review]', '[a,b]', '[[x]]']);
    parts.push(`\\${cmd}${opt}{${pkg}${chance(0.2) ? `,${pick(PACKAGES)}` : ''}}`);
  }
  if (chance(0.4))
    parts.push(pick(['\\chapter{A}', '\\chapters', '\\chapter_x', '\\chapter', 'chapter']));
  if (chance(0.3))
    parts.push(
      pick([
        '\\documentclass{article}',
        '\\documentclass[a4paper]{report}',
        '\\documentclass[x{y]{z}',
        '\\documentclass{ }',
      ]),
    );
  return parts.join(pick(['\n', ' ', '']));
}
const CLASSES = [
  undefined,
  '',
  'article',
  'report',
  'book',
  'memoir',
  'scrbook',
  'Report',
  'phdthesis',
  'MyThesis',
  'dissertationx',
  'ſthesis',
  'thesıs',
  ...STYLE_FILES.filter((f) => f.endsWith('.cls')).map((f) => f.slice(0, -4)),
  'neurips_2026',
];
const FILE_NAMES = [
  ...STYLE_FILES,
  ...STYLE_FILES.map((f) => f.toUpperCase()),
  ...STYLE_FILES.map((f) => `sub/${f}`),
  ...STYLE_FILES.map((f) => `sub\\dir\\${f}`),
  'refs.bst',
  'x.sty ',
  'x.STY',
  'ſty.sty',
  'x.ſty',
  'main.tex',
  'a.sty\n',
  'İ.cls',
];

function makeCase() {
  switch (int(6)) {
    case 0:
      return { op: 'resolve', name: pick(NAMES) };
    case 1:
    case 2:
      return { op: 'resolve', inline: inline() };
    case 3:
      return { op: 'styles', file: pick([...FILE_NAMES, 'zzz.sty', '']) };
    case 4:
      return { op: 'class', source: sources() };
    default: {
      const c = {
        op: 'guess',
        sources: sources(),
        fileNames: Array.from({ length: int(4) }, () => pick(FILE_NAMES)),
      };
      const cls = pick(CLASSES);
      if (cls !== undefined) c.documentClass = cls;
      return c;
    }
  }
}

function typescript(c) {
  switch (c.op) {
    case 'resolve':
      try {
        return { profile: resolveProfile(c.name ?? c.inline) };
      } catch (e) {
        return { error: e.message };
      }
    case 'styles':
      return profilesForStyleFile(c.file);
    case 'class':
      return documentClassName(c.source);
    default:
      return guessVenue({
        sources: c.sources,
        fileNames: c.fileNames,
        documentClass: c.documentClass,
      });
  }
}

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map((c) => JSON.parse(JSON.stringify(typescript(c) ?? null)));

if (capture) {
  const file = join(ROOT, 'tests/golden/venue/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.map((input, i) => ({ input, output: expected[i] })),
      null,
      1,
    )}\n`,
  );
  const profiles = Object.fromEntries(
    [...BUILTINS, ...VENUES].map((name) => [name, resolveProfile(name)]),
  );
  writeFileSync(join(dirname(file), 'profiles.json'), `${JSON.stringify(profiles, null, 1)}\n`);
  console.log(
    `venue-fuzz: wrote ${cases.length} cases and ${Object.keys(profiles).length} profiles to ${dirname(file)}`,
  );
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`venue-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(sortKeys(expected[i]));
  const b = JSON.stringify(sortKeys(got[i]));
  if (a !== b) {
    console.error(
      `venue-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i])}\nts:   ${a}\nrust: ${b}`,
    );
    process.exit(1);
  }
}
console.log(`venue-fuzz: ${cases.length} cases agree`);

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
