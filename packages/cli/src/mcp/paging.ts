/**
 * The `check` tool's output: its JSON Schema, and paging through a long report rule by
 * rule. `check` returns the first problems of each rule; every rule it cut down has an
 * `omitted` entry with a `cursor`. Calling `check` again with that cursor (and the same
 * other arguments) returns the next problems of that rule, with the others counted, so
 * an agent can read 1,600 undefined references in pages instead of 1.5 MB at once.
 */
import { CHECK_IDS } from '@overfull/core';

type Json = Record<string, unknown>;

/** Where a page starts: the rule and how many of its problems come before. */
export interface Cursor {
  rule: string;
  skip: number;
}

const RULE_ID = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;

/** An opaque cursor: base64url of `rule:skip`. */
export function encodeCursor(c: Cursor): string {
  return Buffer.from(`${c.rule}:${c.skip}`, 'utf8').toString('base64url');
}

/** The cursor `encodeCursor` made, or undefined for anything else. */
export function decodeCursor(s: string): Cursor | undefined {
  if (!/^[A-Za-z0-9_-]{1,200}$/.test(s)) return undefined;
  const m = /^([a-z0-9-]{1,64}):(\d{1,7})$/.exec(Buffer.from(s, 'base64url').toString('utf8'));
  if (!m || !RULE_ID.test(m[1] as string)) return undefined;
  return { rule: m[1] as string, skip: Number(m[2]) };
}

const asObject = (v: unknown): Json | undefined =>
  typeof v === 'object' && v !== null && !Array.isArray(v) ? (v as Json) : undefined;
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const ruleOf = (p: unknown) => asObject(p)?.rule;

/**
 * Adds a cursor to every `omitted` entry of a report cut down to the first problems of
 * each rule: the cursor lists that rule's problems after the ones shown.
 */
export function withCursors(report: Json): Json {
  return {
    ...report,
    checks: list(report.checks).map((c) => {
      const o = asObject(c);
      if (!o || !Array.isArray(o.omitted)) return c;
      const problems = list(o.problems);
      return {
        ...o,
        omitted: o.omitted.map((x) => {
          const e = asObject(x);
          if (!e || typeof e.rule !== 'string' || !RULE_ID.test(e.rule)) return x;
          const shown = problems.filter((p) => ruleOf(p) === e.rule).length;
          return { ...e, cursor: encodeCursor({ rule: e.rule, skip: shown }) };
        }),
      };
    }),
  };
}

/**
 * One page of a report that holds only the problems of `cursor.rule` (`check --rule`):
 * at most `max` of them (0: all) after the first `cursor.skip`. The rest of the rule is
 * counted in `omitted`, so the status and every count still say what the run found, and
 * `page` says which part this is and where the next one starts.
 */
export function pageOf(report: Json, cursor: Cursor, max: number): Json {
  const total = list(report.checks)
    .flatMap((c) => list(asObject(c)?.problems))
    .filter((p) => ruleOf(p) === cursor.rule).length;
  const end = max > 0 ? cursor.skip + max : total;
  const next = end < total ? encodeCursor({ rule: cursor.rule, skip: end }) : undefined;
  let seen = 0;
  const checks = list(report.checks).map((c) => {
    const o = asObject(c);
    if (!o) return c;
    const kept: unknown[] = [];
    let left = 0;
    let severity: unknown;
    for (const p of list(o.problems)) {
      if (ruleOf(p) !== cursor.rule) {
        kept.push(p);
        continue;
      }
      const i = seen++;
      if (i >= cursor.skip && i < end) kept.push(p);
      else {
        left++;
        severity = asObject(p)?.severity;
      }
    }
    // The other rules, left out by `--rule`: each cursor lists one from its start.
    const others = list(o.omitted).map((x) => {
      const e = asObject(x);
      return e && typeof e.rule === 'string' && RULE_ID.test(e.rule)
        ? { ...e, cursor: encodeCursor({ rule: e.rule, skip: 0 }) }
        : x;
    });
    const mine = left
      ? [{ rule: cursor.rule, severity, count: left, ...(next ? { cursor: next } : {}) }]
      : [];
    const omitted = [...others, ...mine];
    const { omitted: _omitted, ...rest } = o;
    return { ...rest, problems: kept, ...(omitted.length ? { omitted } : {}) };
  });
  return {
    ...report,
    checks,
    page: {
      rule: cursor.rule,
      from: cursor.skip + 1,
      to: Math.min(end, total),
      of: total,
      ...(next ? { next } : {}),
    },
  };
}

const str = { type: 'string' } as const;
const int = { type: 'integer' } as const;
const severity = { type: 'string', enum: ['error', 'warning', 'info'] } as const;

const PROBLEM = {
  type: 'object',
  properties: {
    rule: str,
    check: { type: 'string', enum: [...CHECK_IDS] },
    severity,
    message: str,
    location: {
      type: 'object',
      properties: { file: str, line: int, column: int, end_line: int, end_column: int, page: int },
    },
    detail: str,
    fix: str,
    related: int,
    data: { type: 'object' },
  },
  required: ['rule', 'check', 'severity', 'message'],
};

/**
 * The `check` tool's `outputSchema`: the report of `overfull check --json` as the tool
 * returns it (no `evidence`), with the paging fields. Fields may be added within v4, so
 * objects do not forbid others.
 */
export const REPORT_OUTPUT_SCHEMA: Json = {
  type: 'object',
  properties: {
    tool: { type: 'string', enum: ['overfull'] },
    version: str,
    schema_version: int,
    target: str,
    assumed: {
      type: 'object',
      properties: {
        main: str,
        mainSource: str,
        jobname: str,
        profile: str,
        profileHow: str,
        bib: { type: 'array', items: str },
      },
      required: ['main', 'mainSource', 'jobname', 'profile', 'bib'],
    },
    status: { type: 'string', enum: ['pass', 'warn', 'fail', 'skipped', 'incomplete'] },
    checks: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          check: { type: 'string', enum: [...CHECK_IDS] },
          status: { type: 'string', enum: ['pass', 'warn', 'fail', 'skipped'] },
          summary: str,
          skippedReason: str,
          stats: { type: 'object', additionalProperties: { type: 'number' } },
          problems: { type: 'array', items: PROBLEM },
          omitted: {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                rule: str,
                severity,
                count: int,
                cursor: {
                  type: 'string',
                  description:
                    'Pass it to check, with the same other arguments, for the next problems of this rule.',
                },
              },
              required: ['rule', 'severity', 'count'],
            },
          },
        },
        required: ['check', 'status', 'problems'],
      },
    },
    page: {
      type: 'object',
      description:
        'Present when check was called with a cursor: the problems of `rule` numbered `from` to `to` of `of`; `next` is the cursor of the next page.',
      properties: { rule: str, from: int, to: int, of: int, next: str },
      required: ['rule', 'from', 'to', 'of'],
    },
  },
  required: ['tool', 'version', 'schema_version', 'status', 'checks'],
};
