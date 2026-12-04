/**
 * `--max-problems N` keeps the first N problems of each rule, so an agent can read the
 * report of a long draft; the MCP `check` tool does that by default. What the run found
 * (status, exit code, counts) does not change.
 */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Report } from '@overfull/core';
import { describe, expect, it } from 'vitest';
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
