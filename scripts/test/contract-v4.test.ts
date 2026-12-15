/**
 * The v4 contract: what scripts, agents, workflows and MCP clients depend on. It takes
 * additions only, so every item of `tests/fixtures/cli/contract-v4.json` (written at
 * 4.1.0) must still exist: a rule id, a check id, a command, an exit code, an MCP tool or
 * one of its arguments, an Action input or output. New items need no change to the baseline.
 * The MCP part runs the debug binary (`cargo build -p overfull-cli`); without one it is skipped.
 */
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';

const root = join(import.meta.dirname, '..', '..');
const read = (path: string) => readFileSync(join(root, path), 'utf8');
const baseline = JSON.parse(read('tests/fixtures/cli/contract-v4.json')) as {
  commands: string[];
  exitCodes: number[];
  checks: string[];
  rules: string[];
  mcpTools: Record<string, string[]>;
  actionInputs: string[];
  actionOutputs: string[];
};
const cli = JSON.parse(read('crates/overfull-cli/data/cli.json')) as {
  commands: Record<string, unknown>;
  rules: { id: string; check: string }[];
};

/** The items of `before` that are not in `now`. */
const removed = (before: string[], now: Iterable<string>) => {
  const have = new Set(now);
  return before.filter((x) => !have.has(x));
};

const binary = process.env.OVERFULL_BIN ?? join(root, 'target', 'debug', 'overfull');

describe('the v4 contract takes additions only', () => {
  it('keeps every rule id and check id', () => {
    expect(
      removed(
        baseline.rules,
        cli.rules.map((r) => r.id),
      ),
    ).toEqual([]);
    expect(removed(baseline.checks, new Set(cli.rules.map((r) => r.check)))).toEqual([]);
  });

  it('keeps every command', () => {
    expect(removed(baseline.commands, Object.keys(cli.commands))).toEqual([]);
  });

  it('keeps the exit codes in the reference', () => {
    const table = read('docs/guide/cli.md').split(/^## Exit codes$/m)[1] as string;
    const codes = [...table.matchAll(/^\| (\d+) \|/gm)].map((m) => Number(m[1]));
    expect(baseline.exitCodes.filter((c) => !codes.includes(c))).toEqual([]);
  });

  it('keeps every Action input and output', () => {
    const action = parse(read('action.yml')) as {
      inputs: Record<string, unknown>;
      outputs?: Record<string, unknown>;
    };
    expect(removed(baseline.actionInputs, Object.keys(action.inputs))).toEqual([]);
    expect(removed(baseline.actionOutputs, Object.keys(action.outputs ?? {}))).toEqual([]);
  });

  it.skipIf(!existsSync(binary))('keeps every MCP tool and argument', () => {
    const input = `${[
      {
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2024-11-05',
          capabilities: {},
          clientInfo: { name: 'contract', version: '1' },
        },
      },
      { jsonrpc: '2.0', id: 2, method: 'tools/list' },
    ]
      .map((m) => JSON.stringify(m))
      .join('\n')}\n`;
    const out = execFileSync(binary, ['mcp', '--allow-build'], {
      input,
      encoding: 'utf8',
      timeout: 20000,
    });
    const list = out
      .split('\n')
      .filter(Boolean)
      .map(
        (l) =>
          JSON.parse(l) as {
            id: number;
            result: {
              tools: { name: string; inputSchema: { properties?: Record<string, unknown> } }[];
            };
          },
      )
      .find((m) => m.id === 2);
    const tools = list?.result.tools ?? [];
    for (const [name, args] of Object.entries(baseline.mcpTools)) {
      const tool = tools.find((t) => t.name === name);
      expect(tool, name).toBeDefined();
      expect(removed(args, Object.keys(tool?.inputSchema.properties ?? {})), name).toEqual([]);
    }
  });
});
