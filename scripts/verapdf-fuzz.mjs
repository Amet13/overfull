#!/usr/bin/env node
// Differential fuzzing of the veraPDF report parser: mutates the fixture reports (text edits,
// entity and CDATA tricks, JSON value swaps) and compares the TypeScript
// (packages/core/src/pdf/verapdf.ts) with the Rust crate `overfull-pdf`
// (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-pdf --example verapdf
//   node scripts/verapdf-fuzz.mjs [--rounds 200] [--seed 1]
//
// Exits 1 on the first divergence and writes the case to a new temporary directory.

import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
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
const { parseVeraPdfReport } = await import('../packages/core/src/pdf/verapdf.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 200);
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const bin = join(ROOT, 'target/release/examples/verapdf');

const dir = join(ROOT, 'packages/core/test/fixtures/pdf');
const names = [
  'verapdf-ua1.xml',
  'verapdf-ua2.json',
  'verapdf-compliant.json',
  'verapdf-untagged-ua2.json',
];
const fixtures = names.map((n) => readFileSync(join(dir, n), 'utf8'));

const TRICKS = [
  '&#99999999;',
  '&#xD800;',
  '&#x1F600;',
  '&#65;',
  '&#0;',
  '&amp;lt;',
  '&amp;#65;',
  '&#38;lt;',
  '<![CDATA[a & <b>]]>',
  '<![CDATA[unclosed',
  ']]>',
  'é',
  '😀',
  ' ',
  ' ',
  '﻿',
  'pages[7]',
  'pages[99999999999999999999]',
  'pages[0]/pages[3]',
];
const PRIMITIVES = [
  null,
  true,
  false,
  0,
  -1,
  2.5,
  1e21,
  1e-7,
  '12abc',
  '  7',
  '-3',
  '+4',
  '0x10',
  '',
  '  Padded  ',
  'FAILED',
  'Passed',
  [],
  [3, 4],
  [null, '5'],
  [[1]],
  {},
  { exceptionMessage: ' boom ' },
  { message: 'oops' },
  'text',
  1.5e300,
  123456789012345680000,
];
const KEYS = [
  'status',
  'ruleStatus',
  'failedChecks',
  'testNumber',
  'clause',
  'specification',
  'description',
  'context',
  'checks',
  'ruleSummaries',
  'rules',
  'details',
  'jobs',
  'validationResult',
  'validationReport',
  'taskException',
  'compliant',
  'isCompliant',
  'profileName',
  'statement',
  'passedRules',
  'failedRules',
  'report',
];

function textMutate(text) {
  let out = text;
  for (let i = 1 + int(4); i > 0; i--) {
    const at = int(out.length + 1);
    const m = random();
    if (m < 0.3) out = out.slice(0, at) + pick(TRICKS) + out.slice(at);
    else if (m < 0.45) out = out.slice(0, at) + out.slice(at + 1 + int(40));
    else if (m < 0.6) out = out.slice(0, at);
    else if (m < 0.75)
      out = out.replace(/status="failed"/, pick(['status="passed"', "status = 'failed'", '']));
    else if (m < 0.85) out = out.replace(/<description>/, `<description>${pick(TRICKS)}`);
    else if (m < 0.92) out = pick(['', '\n', '\r\n  ', '﻿']) + out;
    else
      out = out.replace(
        /isCompliant="[a-z]*"/,
        pick(['isCompliant=""', 'compliant="true"', 'isCompliant="TRUE"']),
      );
  }
  return out;
}

function jsonMutate(value) {
  const nodes = [];
  const walk = (v) => {
    if (v && typeof v === 'object') {
      nodes.push(v);
      for (const k of Object.keys(v)) walk(v[k]);
    }
  };
  walk(value);
  for (let i = 1 + int(4); i > 0; i--) {
    const node = pick(nodes);
    const keys = Object.keys(node);
    const m = random();
    if (Array.isArray(node)) {
      if (m < 0.5 && node.length > 0) node[int(node.length)] = pick(PRIMITIVES);
      else if (m < 0.8) node.push(structuredClone(pick(node.length ? node : [null])));
      else node.splice(int(node.length + 1), 1);
    } else if (m < 0.5 && keys.length > 0) node[pick(keys)] = pick(PRIMITIVES);
    else if (m < 0.75) node[pick(KEYS)] = pick(PRIMITIVES);
    else if (m < 0.9 && keys.length > 0) delete node[pick(keys)];
    else if (keys.length > 0) {
      const k = pick(keys);
      node[k] = typeof node[k] === 'string' ? `${pick(TRICKS)}${node[k]}` : node[k];
    }
  }
  return value;
}

function makeReport() {
  const idx = int(fixtures.length);
  const text = fixtures[idx];
  const m = random();
  if (names[idx].endsWith('.json') && m < 0.6) {
    const out = JSON.stringify(jsonMutate(JSON.parse(text)), null, pick([0, 2]));
    return random() < 0.2 ? pick(['', 'log line\n', '\n', '﻿']) + out : out;
  }
  if (m < 0.97) return textMutate(text);
  return pick([
    '',
    '   ',
    'plain words',
    '[',
    '{"a":1}',
    '[]',
    'x\n[1]',
    '<a/>',
    '<validationReport>',
    'oops\n{}',
  ]);
}

// The Rust parser rejects a lone surrogate escape that JSON.parse accepts; keep it out of the
// generated reports.
const wellFormed = (v) =>
  JSON.parse(JSON.stringify(v), (_k, x) => (typeof x === 'string' ? x.toWellFormed() : x));

const canon = (v) =>
  Array.isArray(v)
    ? v.map(canon)
    : v && typeof v === 'object'
      ? Object.fromEntries(
          Object.keys(v)
            .sort()
            .map((k) => [k, canon(v[k])]),
        )
      : v;

const reports = Array.from({ length: rounds }, () => makeReport().toWellFormed());
const want = wellFormed(reports.map((r) => parseVeraPdfReport(r)));
const run = spawnSync(bin, [], { input: JSON.stringify(reports), maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`rust failed: ${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout.toString());
let bad = 0;
let withFailures = 0;
let errors = 0;
for (let i = 0; i < reports.length && bad === 0; i++) {
  if (want[i].failures.length > 0) withFailures++;
  if (want[i].error) errors++;
  if (JSON.stringify(canon(got[i])) !== JSON.stringify(canon(want[i]))) {
    const file = join(mkdtempSync(join(tmpdir(), 'verapdf-fuzz-')), 'case.txt');
    writeFileSync(file, reports[i]);
    console.error(`DIVERGENCE in case ${i}; report written to ${file}`);
    console.error(
      `  rust: ${JSON.stringify(got[i]).slice(0, 1500)}\n  ts:   ${JSON.stringify(want[i]).slice(0, 1500)}`,
    );
    bad++;
  }
}
if (bad) process.exit(1);
console.log(
  `verapdf-fuzz: ${rounds} reports agree (${withFailures} with failures, ${errors} errors)`,
);
