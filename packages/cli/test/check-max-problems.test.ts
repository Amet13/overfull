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
