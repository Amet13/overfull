#!/usr/bin/env node
// Differential run of the report formats: renders generated reports with the TypeScript
// implementation (packages/core/src/report) and with the Rust crate `overfull-report`, and
// compares every format (docs/design/rust-rewrite.md, phase 2).
//
//   cargo build --release -p overfull-report --example report
//   node scripts/report-fuzz.mjs [--rounds 300] [--seed 1]
//
// The reports are built from the golden build and output checks (tests/golden/log) with
// extra checks, hostile text (control characters, backticks, `::` commands, HTML, unicode
// spaces), `omitted` lists and random options. Exits 1 on the first divergence and writes
// the case to a new temporary directory.

import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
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
const originalEmit = process.emit;
process.emit = function quiet(event, warning, ...rest) {
  if (event === 'warning' && warning?.name === 'ExperimentalWarning') return false;
  return originalEmit.call(this, event, warning, ...rest);
};
const R = await import('../packages/core/src/report/index.ts');
const { allRules, getRule } = await import('../packages/core/src/rules.ts');
const { reportStatus } = await import('../packages/core/src/types.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 300);
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const pick = (list) => list[Math.floor(random() * list.length)];
const chance = (p) => random() < p;

const bin = join(ROOT, 'target/release/examples/report');
const goldenDir = join(ROOT, 'tests/golden/log');
const golden = readdirSync(goldenDir).map((f) =>
  JSON.parse(readFileSync(join(goldenDir, f), 'utf8')),
);

const HOSTILE = [
  '::error file=x::injected',
  '##[warning]x',
  '  ::notice::y',
  'a\nb\r\nc',
  'tab\there',
  '`code` and `` and `unclosed',
  '<script>alert(1)</script> & "quotes" \'single\'',
  'esc\u001b[31mred\u001b[0m',
  'csi\u009bx',
  'bidi\u202ereversed\u2066x\u2069',
  'unicode\u00a0space\u2003em\u3000ideo\ufeffbom',
  'pipe | star * under _ brace {x} [y] ~ hash #',
  'emoji 😀 é ü ß',
  'line\u2028sep\u2029para\u0085nel',
  '%percent% and, comma: colon',
  '',
];
const FILES = [
  'main.tex',
  'chapters/intro.tex',
  'Chapters/Intro.tex',
  'a_b.tex',
  'z.bib',
  'ä.tex',
  'sub dir/x.tex',
  'main.aux',
  './odd.tex',
  'C:\\win\\path.tex',
];

function mutateText(s) {
  return chance(0.15) ? `${s} ${pick(HOSTILE)}` : s;
}

function problem(check) {
  const loc = {};
  if (chance(0.7)) loc.file = pick(FILES);
  if (chance(0.7)) loc.line = Math.floor(random() * 300);
  if (chance(0.2)) loc.column = Math.floor(random() * 80);
  if (chance(0.2)) loc.end_line = Math.floor(random() * 300);
  if (chance(0.2)) loc.end_column = Math.floor(random() * 80);
  if (chance(0.3)) loc.page = Math.floor(random() * 30);
  const p = {
    rule: pick([
      'undefined-reference',
      'overfull-box',
      'citation-key-missing',
      'pdf-unresolved-reference',
      'verapdf-8-2-5-26',
      'verapdf-7-1-3',
      'tex-error',
      'x y/z',
    ]),
    check,
    severity: pick(['error', 'warning', 'info']),
    message: pick(HOSTILE) || 'message',
  };
  if (chance(0.8)) p.location = loc;
  if (chance(0.6)) p.detail = pick(HOSTILE);
  if (chance(0.6)) p.fix = pick(HOSTILE);
  if (chance(0.2)) p.related = Math.floor(random() * 5);
  if (chance(0.4))
    p.evidence = Array.from({ length: Math.floor(random() * 8) }, () => pick(HOSTILE)).join('\n');
  if (chance(0.4))
    p.data = {
      key: pick(HOSTILE) || 'k',
      z: 1,
      a: { y: 2, b: [3, 'x'] },
      authorProvided: chance(0.5),
    };
  return p;
}

function buildReport() {
  const g = pick(golden);
  const checks = [structuredClone(g.build), structuredClone(g.output)];
  for (const id of ['references', 'accessibility', 'venue']) {
    if (!chance(0.6)) continue;
    const problems = Array.from({ length: Math.floor(random() * (chance(0.1) ? 90 : 6)) }, () =>
      problem(id),
    );
    const status = problems.some((p) => p.severity === 'error')
      ? 'fail'
      : problems.some((p) => p.severity === 'warning')
        ? 'warn'
        : 'pass';
    const c = { check: id, status, problems };
    if (chance(0.7)) c.summary = pick(HOSTILE) || 'summary';
    if (chance(0.3)) c.stats = { z: 1, a: 2 };
    checks.push(c);
  }
  for (const c of checks) {
    for (const p of c.problems) {
      p.message = mutateText(p.message);
      if (p.fix) p.fix = mutateText(p.fix);
      if (p.location?.file && chance(0.1)) p.location.file = pick(FILES);
    }
    if (chance(0.1)) {
      c.status = 'skipped';
      c.skippedReason = pick(HOSTILE) || 'because';
      if (chance(0.5)) c.problems = [];
    }
    if (chance(0.2) && c.problems.length) {
      c.omitted = [
        {
          rule: pick(HOSTILE) || 'r',
          severity: pick(['error', 'warning', 'info']),
          count: 1 + Math.floor(random() * 30),
        },
      ];
    }
  }
  checks.sort(() => (chance(0.1) ? 1 : -1));
  const report = {
    tool: 'overfull',
    version: pick(['4.2.0', '4.3.0-rc.1', pick(HOSTILE) || '1']),
    status: reportStatus(checks),
    checks,
  };
  if (chance(0.8)) report.target = pick(['paper', 'a/b', ...HOSTILE]);
  if (chance(0.3)) {
    report.assumed = {
      main: pick(FILES),
      mainSource: 'auto',
      jobname: 'main',
      profile: 'generic',
      bib: ['r.bib'],
    };
  }
  return JSON.parse(JSON.stringify(report));
}

function options() {
  const o = {};
  if (chance(0.5)) o.color = true;
  if (chance(0.5)) o.verbose = true;
  if (chance(0.5)) o.perRule = Math.floor(random() * 4);
  if (chance(0.3)) o.maxBytes = 2200 + Math.floor(random() * 4000);
  if (chance(0.3)) o.fullReport = pick(HOSTILE);
  if (chance(0.5)) o.sarifRoot = pick(['', '.', './', 'sub/dir//', 'a\\b']);
  if (chance(0.3)) o.fallbackFile = pick(FILES);
  if (chance(0.5)) o.annRoot = pick(['', '.', './', 'sub/dir//']);
  if (chance(0.3)) o.annLimit = Math.floor(random() * 6);
  if (chance(0.3)) {
    o.fixes = Array.from({ length: 1 + Math.floor(random() * 2) }, () => ({
      rule: pick(HOSTILE) || 'r',
      file: pick(FILES),
      line: 1 + Math.floor(random() * 50),
      diff: `--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-${pick(HOSTILE)}\n+${pick(HOSTILE)}\n context\n${chance(0.5) ? '' : 'tail\n'}`,
    }));
  }
  o.limit = pick([0, 1, 2, 3, 0.5, 25]);
  if (chance(0.3)) o.above = Math.floor(random() * 3);
  o.only = chance(0.5)
    ? [pick(['undefined-reference', 'overfull-box', 'tex-error', 'verapdf-7-1-3', 'x y/z'])]
    : [];
  return o;
}

function reference(report, o) {
  const limit = o.limit;
  return {
    human: R.formatHuman(report, { color: o.color ?? false, verbose: o.verbose ?? false }),
    json: R.formatJson(report),
    markdown: R.formatMarkdown(report, {
      perRule: o.perRule,
      maxBytes: o.maxBytes,
      fullReport: o.fullReport,
    }),
    sarif: R.formatSarif(report, { root: o.sarifRoot, fallbackFile: o.fallbackFile }),
    html: R.formatHtml(report, { fixes: o.fixes }),
    annotations: R.githubAnnotations(report, { root: o.annRoot, limit: o.annLimit }),
    limited: R.limitProblems(report, limit, { above: o.above }),
    only: R.onlyRules(report, o.only),
  };
}

function rulesFor(report) {
  const rules = allRules();
  const extra = new Map();
  for (const c of report.checks) {
    for (const p of c.problems) {
      const info = getRule(p.rule);
      if (info && !rules.some((r) => r.id === p.rule)) extra.set(p.rule, info);
    }
  }
  return [...rules, ...extra.values()];
}

function canon(v) {
  if (Array.isArray(v)) return v.map(canon);
  if (v && typeof v === 'object') {
    return Object.fromEntries(
      Object.keys(v)
        .sort()
        .map((k) => [k, canon(v[k])]),
    );
  }
  return v;
}
const same = (a, b) =>
  typeof a === 'string' || typeof b === 'string'
    ? a === b
    : JSON.stringify(canon(a)) === JSON.stringify(canon(b));

let bad = 0;
for (let round = 0; round < rounds && bad === 0; round++) {
  const report = buildReport();
  const o = options();
  const want = JSON.parse(JSON.stringify(reference(report, o)));
  const input = JSON.stringify({ report, rules: rulesFor(report), options: o });
  const run = spawnSync(bin, [], { input, maxBuffer: 1 << 28 });
  const dir = () => mkdtempSync(join(tmpdir(), 'report-fuzz-'));
  if (run.status !== 0) {
    const file = join(dir(), 'case.json');
    writeFileSync(file, input);
    console.error(`rust failed: ${run.stderr}\n  case written to ${file}`);
    bad++;
    break;
  }
  const got = JSON.parse(run.stdout.toString());
  for (const part of Object.keys(want)) {
    if (same(got[part], want[part])) continue;
    const file = join(dir(), 'case.json');
    writeFileSync(file, input);
    console.error(`DIVERGENCE in ${part} (round ${round}); case written to ${file}`);
    const a = (
      typeof got[part] === 'string' ? got[part] : JSON.stringify(got[part], null, 1)
    ).split('\n');
    const b = (
      typeof want[part] === 'string' ? want[part] : JSON.stringify(want[part], null, 1)
    ).split('\n');
    for (let i = 0; i < Math.max(a.length, b.length); i++) {
      if (a[i] !== b[i]) {
        console.error(
          `  line ${i + 1}\n  rust: ${JSON.stringify(a[i])}\n  ts:   ${JSON.stringify(b[i])}`,
        );
        break;
      }
    }
    bad++;
    break;
  }
}
if (bad) process.exit(1);
console.log(`${rounds} generated reports in 8 formats: Rust and TypeScript agree`);
