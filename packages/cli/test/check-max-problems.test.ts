/**
 * `--max-problems N` keeps the first N problems of each rule, so an agent can read the
 * report of a long draft; the MCP `check` tool does that by default. What the run found
 * (status, exit code, counts) does not change.
 */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Report } from '@overfull/core';
import { describe, expect, it } from 'vitest';
import { fullReportOf } from '../src/commands/check.js';
import { main } from '../src/main.js';
import { createMcpServer } from '../src/mcp/protocol.js';
import { createTools } from '../src/mcp/tools.js';
import { memIo, tempDir } from './helpers.js';

/** A built draft whose log has `n` undefined references. */
function draft(n: number): string {
  const dir = tempDir();
  writeFileSync(
    join(dir, 'main.tex'),
    '\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n',
  );
  const warnings = Array.from(
    { length: n },
    (_, i) => `LaTeX Warning: Reference \`fig:${i}' on page 1 undefined on input line ${i + 3}.\n`,
  );
  writeFileSync(join(dir, 'main.log'), `This is LuaHBTeX\n(./main.tex\n${warnings.join('')})\n`);
  return dir;
}

const args = ['check', '--json', '--offline', '--checks', 'build,output'];
const output = (r: Report) => r.checks.find((c) => c.check === 'output');

describe('check --max-problems', () => {
  it('keeps the first N of each rule, says how many it left out, and exits the same', async () => {
    const dir = draft(40);
    const full = memIo(dir);
    const fullCode = await main(args, full);
    const all = JSON.parse(full.stdoutText()) as Report;
    expect(output(all)?.problems.length).toBeGreaterThanOrEqual(40);

    const io = memIo(dir);
    expect(await main([...args, '--max-problems', '3'], io)).toBe(fullCode);
    const short = JSON.parse(io.stdoutText()) as Report;
    expect(short.status).toBe(all.status);
    const build = output(short);
    expect(build?.problems.filter((p) => p.rule === 'undefined-reference')).toHaveLength(3);
    const total = output(all)?.problems.filter((p) => p.rule === 'undefined-reference') ?? [];
    expect(build?.omitted).toEqual([
      { rule: 'undefined-reference', severity: total[0]?.severity, count: total.length - 3 },
    ]);
  });

  it('is a usage error unless it is a whole number of at least 1', async () => {
    for (const bad of ['0', '-1', 'x', '2.5']) {
      expect(await main([...args, '--max-problems', bad], memIo(draft(1))), bad).toBe(2);
    }
  });
});

describe('check --rule and the terminal report', () => {
  const human = ['check', '--offline', '--checks', 'build,output'];

  it('shows the first 10 of a rule with more than 20 in the terminal', async () => {
    const io = memIo(draft(30));
    const code = await main(human, io);
    const lines = io.stdoutText().split('\n');
    expect(
      lines.filter((l) => l.includes('undefined-reference') && l.includes('fig:')),
    ).toHaveLength(10);
    expect(io.stdoutText()).toContain(
      '… 20 more undefined-reference in output (--rule undefined-reference)',
    );
    expect(code).toBe(await main([...args], memIo(draft(30))));
  });

  it('shows every problem with --verbose or --rule, and 20 or fewer as they are', async () => {
    const count = (io: ReturnType<typeof memIo>) =>
      io
        .stdoutText()
        .split('\n')
        .filter((l) => /fig:\d+/.test(l) && l.trimEnd().endsWith('undefined-reference')).length;
    const verbose = memIo(draft(30));
    await main([...human, '--verbose'], verbose);
    expect(count(verbose)).toBe(30);
    const rule = memIo(draft(30));
    await main([...human, '--rule', 'undefined-reference'], rule);
    expect(count(rule)).toBe(30);
    const twenty = memIo(draft(20));
    await main(human, twenty);
    expect(count(twenty)).toBe(20);
  });

  it('--rule keeps only that rule in JSON, counts the others and exits the same', async () => {
    const dir = draft(5);
    const full = memIo(dir);
    const fullCode = await main(args, full);
    const all = JSON.parse(full.stdoutText()) as Report;
    const io = memIo(dir);
    expect(await main([...args, '--rule', 'undefined-reference'], io)).toBe(fullCode);
    const only = JSON.parse(io.stdoutText()) as Report;
    expect(only.status).toBe(all.status);
    const rules = new Set(only.checks.flatMap((c) => c.problems.map((p) => p.rule)));
    expect([...rules]).toEqual(['undefined-reference']);
    const others = all.checks
      .flatMap((c) => c.problems)
      .filter((p) => p.rule !== 'undefined-reference');
    const omitted = only.checks.flatMap((c) => c.omitted ?? []).reduce((n, o) => n + o.count, 0);
    expect(omitted).toBe(others.length);
  });

  it('an unknown rule is a usage error that suggests the closest one', async () => {
    const io = memIo(draft(1));
    expect(await main([...human, '--rule', 'undefined-refrence'], io)).toBe(2);
    expect(io.stderrText()).toContain('did you mean "undefined-reference"');
  });
});

describe('MCP check', () => {
  async function call(dir: string, a: Record<string, unknown> = {}) {
    const server = createMcpServer({
      version: '9.9.9',
      tools: createTools({ cwd: dir, env: { PATH: process.env.PATH }, run: main }),
    });
    await server.handle(
      JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-11-25',
          capabilities: {},
          clientInfo: { name: 't', version: '1' },
        },
      }),
    );
    const line = await server.handle(
      JSON.stringify({
        jsonrpc: '2.0',
        id: 2,
        method: 'tools/call',
        params: { name: 'check', arguments: { offline: true, checks: ['build', 'output'], ...a } },
      }),
    );
    const res = (JSON.parse(line as string) as { result: { content: { text: string }[] } }).result;
    return {
      text: res.content[0]?.text ?? '',
      report: JSON.parse(res.content[0]?.text ?? '{}') as Report,
    };
  }

  it('returns at most 20 problems of each rule, without evidence, by default', async () => {
    const { text, report } = await call(draft(3000));
    const build = output(report);
    expect(build?.problems.filter((p) => p.rule === 'undefined-reference')).toHaveLength(20);
    expect(build?.problems.some((p) => p.evidence !== undefined)).toBe(false);
    expect(build?.omitted?.[0]).toMatchObject({ rule: 'undefined-reference' });
    expect(text.length).toBeLessThan(50_000);
  });

  it('returns every problem with maxProblems 0', async () => {
    const { report } = await call(draft(30), { maxProblems: 0 });
    expect(
      output(report)?.problems.filter((p) => p.rule === 'undefined-reference').length,
    ).toBeGreaterThanOrEqual(30);
    expect(output(report)?.omitted).toBeUndefined();
  });
});

describe('check --markdown, the job summary', () => {
  it('lists the first 20 problems of a rule and counts the rest', async () => {
    const io = memIo(draft(40));
    await main(['check', '--markdown', '--offline', '--checks', 'build,output'], io);
    const md = io.stdoutText();
    expect(md.match(/<sub>undefined-reference<\/sub>/g)).toHaveLength(20);
    expect(md).toMatch(/\d+ more `undefined-reference` in output/);
  });

  it('names the other report the same run writes, for the items it leaves out', () => {
    const dir = tempDir();
    const target = (path: string) => ({ path: join(dir, path), inProject: true });
    expect(
      fullReportOf(
        [
          { format: 'markdown', target: { path: '/runner/summary', inProject: false } },
          { format: 'json', target: target('out/report.json') },
          { format: 'html', target: target('overfull-report.html') },
        ],
        dir,
      ),
    ).toBe('Every item is in `overfull-report.html`.');
    expect(
      fullReportOf([{ format: 'sarif', target: { path: '/tmp/o.sarif', inProject: false } }], dir),
    ).toBe('Every item is in `/tmp/o.sarif`.');
    expect(fullReportOf([{ format: 'markdown', target: target('s.md') }], dir)).toBeUndefined();
  });
});

/**
 * The `check` tool declares its output (`outputSchema`), and pages through a rule with
 * `cursor`: each `omitted` entry carries one, and the pages of a rule, read one after
 * the other, are its problems in order.
 */
describe('MCP check: outputSchema and cursor paging', () => {
  type Schema = {
    type?: string;
    enum?: unknown[];
    properties?: Record<string, Schema>;
    required?: string[];
    items?: Schema;
    additionalProperties?: Schema | boolean;
  };
  /** The JSON Schema subset REPORT_OUTPUT_SCHEMA uses; returns the first error's path. */
  function invalid(v: unknown, s: Schema, at = '$'): string | undefined {
    const t = Array.isArray(v) ? 'array' : v === null ? 'null' : typeof v;
    if (s.type === 'integer' ? !Number.isInteger(v) : s.type && s.type !== t) return `${at}: ${t}`;
    if (s.enum && !s.enum.includes(v)) return `${at}: ${String(v)} not in enum`;
    if (Array.isArray(v) && s.items) {
      for (const [i, x] of v.entries()) {
        const e = invalid(x, s.items, `${at}[${i}]`);
        if (e) return e;
      }
    }
    if (t === 'object') {
      const o = v as Record<string, unknown>;
      for (const k of s.required ?? []) if (!(k in o)) return `${at}.${k}: missing`;
      for (const [k, x] of Object.entries(o)) {
        const sub =
          s.properties?.[k] ??
          (typeof s.additionalProperties === 'object' ? s.additionalProperties : undefined);
        const e = sub ? invalid(x, sub, `${at}.${k}`) : undefined;
        if (e) return e;
      }
    }
    return undefined;
  }

  async function rpc(dir: string, method: string, params: Record<string, unknown>) {
    const server = createMcpServer({
      version: '9.9.9',
      tools: createTools({ cwd: dir, env: { PATH: process.env.PATH }, run: main }),
    });
    await server.handle(
      JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-11-25',
          capabilities: {},
          clientInfo: { name: 't', version: '1' },
        },
      }),
    );
    const line = await server.handle(JSON.stringify({ jsonrpc: '2.0', id: 2, method, params }));
    return (JSON.parse(line as string) as { result: Record<string, unknown> }).result;
  }
  type Page = Report & {
    page?: { rule: string; from: number; to: number; of: number; next?: string };
    checks: (Report['checks'][number] & { omitted?: { cursor?: string }[] })[];
  };
  async function check(dir: string, a: Record<string, unknown> = {}) {
    const res = await rpc(dir, 'tools/call', {
      name: 'check',
      arguments: { offline: true, checks: ['build', 'output'], ...a },
    });
    return res as { structuredContent: Page; isError?: boolean; content: { text: string }[] };
  }
  const undefinedRefs = (r: Report) =>
    r.checks.flatMap((c) => c.problems).filter((p) => p.rule === 'undefined-reference');

  it('lists the outputSchema of check, and every report it returns follows it', async () => {
    const dir = draft(45);
    const tools = (await rpc(dir, 'tools/list', {})).tools as {
      name: string;
      outputSchema?: Schema;
    }[];
    const schema = tools.find((t) => t.name === 'check')?.outputSchema as Schema;
    expect(schema?.type).toBe('object');
    expect(tools.filter((t) => t.outputSchema).map((t) => t.name)).toEqual(['check']);
    const first = await check(dir);
    const cursor = first.structuredContent.checks.flatMap((c) => c.omitted ?? [])[0]?.cursor;
    const reports = [
      first,
      await check(dir, { cursor }),
      await check(dir, { maxProblems: 0 }),
      // Nothing built: references only, and a skipped document.
      await check(tempDir(), { checks: ['build', 'output', 'references'] }),
    ];
    for (const r of reports) {
      expect(r.isError).toBeUndefined();
      expect(invalid(r.structuredContent, schema)).toBeUndefined();
      expect(JSON.parse(r.content[0]?.text ?? '')).toEqual(r.structuredContent);
    }
  });

  it('pages through a rule: the pages, in order, are its problems', async () => {
    const dir = draft(45);
    const all = undefinedRefs((await check(dir, { maxProblems: 0 })).structuredContent);
    expect(all.length).toBeGreaterThanOrEqual(45);
    const first = await check(dir);
    const shown = undefinedRefs(first.structuredContent);
    expect(shown).toHaveLength(20);
    const entry = first.structuredContent.checks
      .flatMap((c) => c.omitted ?? [])
      .find((o) => o.rule === 'undefined-reference');
    expect(entry?.count).toBe(all.length - 20);
    let cursor = entry?.cursor;
    const read = [...shown];
    for (let n = 0; cursor && n < 10; n++) {
      const page = (await check(dir, { cursor })).structuredContent;
      expect(page.page).toMatchObject({
        rule: 'undefined-reference',
        from: read.length + 1,
        of: all.length,
      });
      const got = undefinedRefs(page);
      read.push(...got);
      expect(page.page?.to).toBe(read.length);
      // The rest of the rule is counted, so every count is the full run's.
      const omitted = page.checks.flatMap((c) => c.omitted ?? []);
      const counted = omitted.filter((o) => o.rule === 'undefined-reference');
      expect(got.length + counted.reduce((s, o) => s + o.count, 0)).toBe(all.length);
      expect(page.status).toBe(first.structuredContent.status);
      cursor = page.page?.next;
    }
    expect(read).toEqual(all);
  });

  it('takes maxProblems as the page size', async () => {
    const dir = draft(45);
    const first = await check(dir, { maxProblems: 5 });
    const cursor = first.structuredContent.checks
      .flatMap((c) => c.omitted ?? [])
      .find((o) => o.rule === 'undefined-reference')?.cursor;
    const page = (await check(dir, { cursor, maxProblems: 5 })).structuredContent;
    expect(page.page).toMatchObject({ from: 6, to: 10 });
    expect(undefinedRefs(page)).toHaveLength(5);
  });

  it('refuses a cursor it did not give', async () => {
    const dir = draft(3);
    for (const cursor of [
      'nope',
      Buffer.from('../x:1').toString('base64url'),
      Buffer.from('a:-1').toString('base64url'),
    ]) {
      const res = await check(dir, { cursor });
      expect(res.isError, cursor).toBe(true);
      expect(res.content[0]?.text).toMatch(/cursor/);
    }
    expect((await check(dir, { cursor: 'a b' })).content[0]?.text).toMatch(/Invalid arguments/);
  });
});
