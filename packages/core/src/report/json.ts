import { type CheckResult, JSON_SCHEMA_VERSION, type Problem, type Report } from '../types.js';
import { sortedProblems } from './shared.js';

const SITE = 'https://amet13.github.io/overfull/';

/** One problem in the shared `paper-pipeline/finding/v1` shape. */
export interface Finding {
  tool: 'overfull';
  rule: string;
  severity: Problem['severity'];
  message: string;
  file?: string;
  line?: number;
  column?: number;
  fix?: string;
  docs_url: string;
}

/** The flat finding list (reading order) that `--json` carries beside the per-check problems. */
export function findings(report: Report): Finding[] {
  return sortedProblems(report).map((p) => {
    const f: Partial<Finding> = {
      tool: 'overfull',
      rule: p.rule,
      severity: p.severity,
      message: p.message,
    };
    if (p.location?.file !== undefined) f.file = p.location.file;
    if (p.location?.line !== undefined) f.line = p.location.line;
    if (p.location?.column !== undefined) f.column = p.location.column;
    if (p.fix !== undefined) f.fix = p.fix;
    f.docs_url = `${SITE}rules/${p.rule}/`;
    return f as Finding;
  });
}

function sortKeys(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === 'object') {
    const out: Record<string, unknown> = {};
    for (const k of Object.keys(v).sort()) out[k] = sortKeys((v as Record<string, unknown>)[k]);
    return out;
  }
  return v;
}

function ordered<T extends object>(obj: T, keys: (keyof T)[]): Partial<T> {
  const out: Partial<T> = {};
  for (const k of keys) if (obj[k] !== undefined) out[k] = obj[k];
  return out;
}

function problem(p: Problem): Partial<Problem> {
  const o = ordered(p, [
    'rule',
    'check',
    'severity',
    'message',
    'location',
    'detail',
    'fix',
    'related',
    'evidence',
    'data',
  ]);
  if (p.location)
    o.location = ordered(p.location, ['file', 'line', 'column', 'end_line', 'end_column', 'page']);
  if (p.data) o.data = sortKeys(p.data) as Record<string, unknown>;
  return o;
}

function check(c: CheckResult): Partial<CheckResult> {
  const o = ordered(c, [
    'check',
    'status',
    'summary',
    'skippedReason',
    'stats',
    'problems',
    'omitted',
  ]);
  if (c.stats) o.stats = sortKeys(c.stats) as Record<string, number>;
  o.problems = c.problems.map((p) => problem(p) as Problem);
  if (c.omitted)
    o.omitted = c.omitted.map((x) => ordered(x, ['rule', 'severity', 'count']) as typeof x);
  return o;
}

/**
 * Pretty JSON of the `Report`, with a stable key order. `schema_version` (Interop v1)
 * follows `version`.
 */
export function formatJson(report: Report): string {
  const head = ordered(report, ['tool', 'version']);
  const o = ordered(report, ['target', 'assumed', 'status', 'checks']);
  if (report.assumed) o.assumed = sortKeys(report.assumed) as Report['assumed'];
  o.checks = report.checks.map((c) => check(c) as CheckResult);
  const doc = { ...head, schema_version: JSON_SCHEMA_VERSION, ...o, findings: findings(report) };
  return `${JSON.stringify(doc, null, 2)}\n`;
}
