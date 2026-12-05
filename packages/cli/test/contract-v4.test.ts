/**
 * The v4 contract: what scripts, agents, workflows and MCP clients depend on. Until v5 it
 * takes additions only, so every item of `fixtures/contract-v4.json` (written at 4.1.0)
 * must still exist: a rule id, a check id, a command, an exit code, an MCP tool or one of
 * its arguments, an Action input or output. A rule that is retired stays as an alias
 * until v5. New items need no change to the baseline.
 */
import { readFileSync } from 'node:fs';
import { allRules, CHECK_IDS, getRule } from '@overfull/core';
import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';
import { main } from '../src/main.js';
import { createTools } from '../src/mcp/tools.js';
import { memIo } from './helpers.js';

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
const baseline = JSON.parse(read('./fixtures/contract-v4.json')) as {
  commands: string[];
  exitCodes: number[];
  checks: string[];
  rules: string[];
  mcpTools: Record<string, string[]>;
  actionInputs: string[];
  actionOutputs: string[];
};

/** The items of `before` that are not in `now`. */
const removed = (before: string[], now: Iterable<string>) => {
  const have = new Set(now);
  return before.filter((x) => !have.has(x));
};

describe('the v4 contract takes additions only', () => {
  it('keeps every rule id and check id', () => {
    const ids = allRules().map((r) => r.id);
    // A retired rule may stay as an alias that `explain` resolves.
    expect(removed(baseline.rules, ids).filter((id) => !getRule(id))).toEqual([]);
    expect(removed(baseline.checks, CHECK_IDS)).toEqual([]);
  });

  it('keeps every command', async () => {
    for (const cmd of baseline.commands) {
      const io = memIo('/');
      expect(await main([cmd, '--help'], io), cmd).toBe(0);
    }
  });

  it('keeps the exit codes in the reference', () => {
    const table = read('../../../docs/guide/cli.md').split(/^## Exit codes$/m)[1] as string;
    const codes = [...table.matchAll(/^\| (\d+) \|/gm)].map((m) => Number(m[1]));
    expect(baseline.exitCodes.filter((c) => !codes.includes(c))).toEqual([]);
  });

  it('keeps every MCP tool and argument', () => {
    const tools = createTools({ cwd: '/', env: {}, run: async () => 0, allowBuild: true });
    for (const [name, args] of Object.entries(baseline.mcpTools)) {
      const tool = tools.find((t) => t.name === name);
      expect(tool, name).toBeDefined();
      expect(removed(args, Object.keys(tool?.inputSchema.properties ?? {})), name).toEqual([]);
    }
  });

  it('keeps every Action input and output', () => {
    const action = parse(read('../../../action.yml')) as {
      inputs: Record<string, unknown>;
      outputs?: Record<string, unknown>;
    };
    expect(removed(baseline.actionInputs, Object.keys(action.inputs))).toEqual([]);
    expect(removed(baseline.actionOutputs, Object.keys(action.outputs ?? {}))).toEqual([]);
  });
});
