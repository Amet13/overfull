/**
 * docs/schema/report.schema.json describes the `--json` report. Every JSON report in the
 * CLI goldens, and a report built from sample problems, must validate against it.
 */
import { readdirSync, readFileSync } from 'node:fs';
import { Ajv } from 'ajv';
import { describe, expect, it } from 'vitest';
import { formatJson, type Report } from '../src/index.js';

const root = new URL('../../../', import.meta.url);
const schema = JSON.parse(readFileSync(new URL('docs/schema/report.schema.json', root), 'utf8'));
const findingSchema = JSON.parse(
  readFileSync(new URL('docs/schema/finding.v1.schema.json', root), 'utf8'),
);
const validateFinding = new Ajv({ allErrors: true, strict: false }).compile(findingSchema);
const validate = new Ajv({ allErrors: true, strict: false }).compile(schema);

function check(doc: unknown, label: string) {
  expect(validate(doc), `${label}: ${JSON.stringify(validate.errors)}`).toBe(true);
  const d = doc as { checks: { problems: unknown[] }[]; findings: unknown[] };
  expect(d.findings.length, label).toBe(d.checks.reduce((n, c) => n + c.problems.length, 0));
  for (const f of d.findings) {
    expect(validateFinding(f), `${label} finding: ${JSON.stringify(validateFinding.errors)}`).toBe(
      true,
    );
  }
}

describe('report JSON schema', () => {
  it('accepts every JSON report in the CLI goldens', () => {
    const dir = new URL('tests/golden/cli/', root);
    let seen = 0;
    for (const f of readdirSync(dir).filter((n) => n.endsWith('.json'))) {
      const golden = JSON.parse(readFileSync(new URL(f, dir), 'utf8'));
      const out = golden.json?.stdout;
      if (typeof out !== 'string') continue;
      const doc = JSON.parse(out);
      if (doc.tool !== 'overfull' || !Array.isArray(doc.checks)) continue;
      check(doc, f);
      seen++;
    }
    expect(seen).toBeGreaterThan(10);
  });

  it('accepts formatJson output, including omitted and skipped checks', () => {
    const report: Report = {
      tool: 'overfull',
      version: '9.9.9',
      status: 'fail',
      checks: [
        {
          check: 'output',
          status: 'fail',
          problems: [
            {
              rule: 'undefined-reference',
              check: 'output',
              severity: 'error',
              message: '??',
              location: { file: 'a.tex', line: 2, column: 1, end_line: 2, end_column: 5 },
            },
          ],
          omitted: [{ rule: 'undefined-reference', severity: 'error', count: 4 }],
        },
        { check: 'venue', status: 'skipped', problems: [], skippedReason: 'no PDF' },
      ],
    };
    check(JSON.parse(formatJson(report)), 'sample');
  });

  it('rejects broken reports', () => {
    const good = JSON.parse(
      formatJson({ tool: 'overfull', version: '1', status: 'pass', checks: [] }),
    );
    expect(validate({ ...good, schema_version: 2 })).toBe(false);
    expect(validate({ ...good, status: 'great' })).toBe(false);
    const bad = (location: object) =>
      validate({
        ...good,
        checks: [
          {
            check: 'build',
            status: 'fail',
            problems: [{ rule: 'x', check: 'build', severity: 'error', message: 'm', location }],
          },
        ],
      });
    expect(bad({ file: '/abs.tex', line: 1 })).toBe(false);
    expect(bad({ column: 3 })).toBe(false);
    expect(bad({ file: 'a.tex', line: 0 })).toBe(false);
    expect(bad({ file: 'a.tex', line: 1 })).toBe(true);
  });
});
