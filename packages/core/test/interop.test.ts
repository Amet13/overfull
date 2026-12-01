/**
 * Interop v1 (docs/interop.md), shared with proofback: the location object in the JSON
 * report and in SARIF, and the top-level fields of the JSON report.
 */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  formatJson,
  formatSarif,
  JSON_SCHEMA_VERSION,
  type Location,
  type Problem,
  type Report,
} from '../src/index.js';
import { figureAltSourceProblems } from '../src/pdf/accessibility.js';
import { anonymityLinkProblems } from '../src/venue/links.js';

const spec = readFileSync(new URL('../../../docs/interop.md', import.meta.url), 'utf8');
const FIELDS = ['file', 'line', 'column', 'end_line', 'end_column', 'page'];

/** The rules of spec section 1 for one location object; returns the broken rules. */
function violations(loc: Record<string, unknown>): string[] {
  const out: string[] = [];
  for (const k of Object.keys(loc)) if (!FIELDS.includes(k)) out.push(`unknown field ${k}`);
  for (const k of ['line', 'column', 'end_line', 'end_column', 'page'])
    if (k in loc && !(Number.isInteger(loc[k]) && (loc[k] as number) >= 1))
      out.push(`${k} must be a 1-based integer`);
  if ('file' in loc) {
    const f = String(loc.file);
    if (
      f.startsWith('/') ||
      /^[A-Za-z]:/.test(f) ||
      f.includes('\\') ||
      f.split('/').includes('..')
    )
      out.push('file must be relative with forward slashes');
  }
  if ('column' in loc && !('line' in loc)) out.push('column needs line');
  if ('end_line' in loc && !('line' in loc)) out.push('end_line needs line');
  if ('end_column' in loc && !('end_line' in loc)) out.push('end_column needs end_line');
  if ('end_line' in loc && (loc.end_line as number) < (loc.line as number))
    out.push('end_line before line');
  if (
    loc.end_line === loc.line &&
    'end_column' in loc &&
    'column' in loc &&
    (loc.end_column as number) < (loc.column as number)
  )
    out.push('end_column before column');
  return out;
}

const tex = [
  '\\documentclass{article}',
  '% https://github.com/commented-out/repo',
  'Code: \\url{https://github.com/alice/secret-project}. 𝔘𝔫𝔦𝔠𝔬𝔡𝔢 then https://gitlab.com/bob/x',
  '  \\begin{tikzpicture}',
  '  \\end{tikzpicture}',
].join('\n');

function sampleProblems(): Problem[] {
  return [
    ...anonymityLinkProblems({ texFiles: [{ path: 'sections/intro.tex', content: tex }] }),
    ...figureAltSourceProblems([{ path: 'sections/intro.tex', content: tex }], 'error'),
    {
      rule: 'undefined-reference',
      check: 'output',
      severity: 'error',
      message: '??',
      location: { page: 3 },
    },
    { rule: 'x', check: 'output', severity: 'info', message: 'nowhere' },
  ];
}

function report(problems: Problem[]): Report {
  return {
    tool: 'overfull',
    version: '9.9.9',
    status: 'fail',
    checks: [{ check: 'venue', status: 'fail', problems }],
  };
}

describe('Interop v1', () => {
  it('docs/interop.md is the shared specification', () => {
    expect(spec.split('\n')[0]).toBe('# Interop v1');
    for (const heading of [
      '## 1. Location object',
      '## 3. Exit codes',
      '## 4. SARIF',
      '## 5. Top-level fields',
    ])
      expect(spec).toContain(heading);
    for (const f of FIELDS) expect(spec).toContain(`| \`${f}\` |`);
  });

  it('fills column and end_column, in code points, where a check knows them', () => {
    const links = sampleProblems().filter((p) => p.rule === 'anonymity-link');
    const line = tex.split('\n')[2] as string;
    expect(links.map((p) => p.location)).toEqual([
      { file: 'sections/intro.tex', line: 3, column: 12, end_line: 3, end_column: 51 },
      expect.objectContaining({ line: 3, end_line: 3 }),
    ]);
    // The second link comes after non-ASCII text: columns count code points, not bytes.
    const second = links[1]?.location as Location;
    // 𝔘𝔫𝔦… are astral characters: two UTF-16 units each, one code point.
    const cps = [...line];
    const start = cps.findIndex((_, i) => cps.slice(i, i + 14).join('') === 'https://gitlab');
    expect(start).toBeLessThan(line.indexOf('https://gitlab'));
    expect(second.column).toBe(start + 1);
    expect(second.end_column).toBe([...line].length + 1);
    const alt = sampleProblems().find((p) => p.rule === 'figure-missing-alt');
    expect(alt?.location).toEqual({
      file: 'sections/intro.tex',
      line: 4,
      column: 3,
      end_line: 4,
      end_column: 22,
    });
  });

  it('the JSON report has the top-level fields and valid location objects', () => {
    const parsed = JSON.parse(formatJson(report(sampleProblems())));
    expect(Object.keys(parsed).slice(0, 3)).toEqual(['tool', 'version', 'schema_version']);
    expect(parsed.schema_version).toBe(JSON_SCHEMA_VERSION);
    const locs = parsed.checks[0].problems
      .map((p: { location?: Record<string, unknown> }) => p.location)
      .filter(Boolean);
    expect(locs.length).toBeGreaterThan(3);
    for (const loc of locs) {
      expect(violations(loc), JSON.stringify(loc)).toEqual([]);
      // Keys in the order the specification lists them.
      const keys = Object.keys(loc);
      expect(keys).toEqual(FIELDS.filter((f) => keys.includes(f)));
    }
  });

  it('SARIF follows section 4: driver, uriBaseId and the region from the location', () => {
    const sarif = JSON.parse(formatSarif(report(sampleProblems()), { fallbackFile: 'main.tex' }));
    const driver = sarif.runs[0].tool.driver;
    expect(sarif.$schema).toBe('https://json.schemastore.org/sarif-2.1.0.json');
    expect(driver).toMatchObject({
      name: 'overfull',
      version: '9.9.9',
      informationUri: 'https://amet13.github.io/overfull/',
    });
    for (const r of sarif.runs[0].results) {
      expect(r.ruleId).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*$/);
      const loc = r.locations?.[0]?.physicalLocation;
      if (!loc) continue;
      expect(loc.artifactLocation.uriBaseId).toBe('%SRCROOT%');
      expect(violations({ file: loc.artifactLocation.uri })).toEqual([]);
    }
    const link = sarif.runs[0].results.find(
      (r: { ruleId: string }) => r.ruleId === 'anonymity-link',
    );
    expect(link.locations[0].physicalLocation.region).toEqual({
      startLine: 3,
      startColumn: 12,
      endLine: 3,
      endColumn: 51,
    });
    const page = sarif.runs[0].results.find(
      (r: { ruleId: string }) => r.ruleId === 'undefined-reference',
    );
    expect(page.locations[0].physicalLocation.region).toEqual({ startLine: 1 });
  });
});
