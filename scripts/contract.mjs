#!/usr/bin/env node
// Language-neutral v4 contract test (docs/design/rust-rewrite.md, oracle step 4).
//
//   OVERFULL_BIN="target/release/overfull" node scripts/contract.mjs
//
// Runs the binary named by OVERFULL_BIN (default `node packages/cli/dist/bin.js`) and checks
// every item of packages/cli/test/fixtures/contract-v4.json that can be seen from outside:
// each command answers `--help` with exit 0, each rule id is explained, every check id has a rule, usage errors exit 2, and the
// MCP server lists every tool with every argument. The Action and exit-code items stay in the
// Vitest file because they read files, not the binary. Exit 0 when the contract holds, 1
// when something is missing, 2 on a usage error.

import { spawn, spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const baseline = JSON.parse(
  readFileSync(join(ROOT, 'packages/cli/test/fixtures/contract-v4.json'), 'utf8'),
);
const cmd = (process.env.OVERFULL_BIN || `node ${join(ROOT, 'packages/cli/dist/bin.js')}`)
  .trim()
  .split(/\s+/);

const run = (...args) => {
  const r = spawnSync(cmd[0], [...cmd.slice(1), ...args], { encoding: 'utf8', timeout: 30000 });
  if (r.error) {
    console.error(`cannot run ${cmd.join(' ')}: ${r.error.message}`);
    process.exit(2);
  }
  return r;
};

const failures = [];
const expect = (ok, what) => {
  if (!ok) failures.push(what);
};

for (const c of baseline.commands) {
  expect(run(c, '--help').status === 0, `command ${c}: --help does not exit 0`);
}

const listing = run('explain', '--list', '--json');
let listed = [];
try {
  listed = JSON.parse(listing.stdout).map((r) => r.id);
} catch {
  failures.push('explain --list --json is not a JSON array');
}
for (const id of baseline.rules) {
  const r = run('explain', id, '--json');
  let ok = r.status === 0;
  try {
    ok = ok && JSON.parse(r.stdout).id !== undefined;
  } catch {
    ok = false;
  }
  expect(ok, `rule ${id}: explain fails`);
}
for (const check of baseline.checks) {
  const first = listed.length > 0 && JSON.parse(listing.stdout).some((r) => r.check === check);
  expect(first, `check ${check}: no rule belongs to it`);
}

expect(run('explain', 'no-such-rule-xyz').status === 2, 'unknown rule does not exit 2');
expect(run('no-such-command-xyz').status === 2, 'unknown command does not exit 2');

// OVERFULL_SKIP_MCP=1 skips the MCP items, for a binary that has not ported `mcp` yet.
const skipMcp = process.env.OVERFULL_SKIP_MCP === '1';
const mcpTools = skipMcp
  ? undefined
  : await new Promise((done) => {
      const child = spawn(cmd[0], [...cmd.slice(1), 'mcp', '--allow-build'], {
        stdio: ['pipe', 'pipe', 'ignore'],
      });
      let buf = '';
      const finish = (value) => {
        clearTimeout(timer);
        child.kill();
        done(value);
      };
      const timer = setTimeout(() => finish(null), 15000);
      child.stdout.on('data', (d) => {
        buf += d;
        for (const line of buf.split('\n')) {
          try {
            const msg = JSON.parse(line);
            if (msg.id === 2) return finish(msg.result?.tools ?? null);
          } catch {}
        }
      });
      child.on('error', () => finish(null));
      child.on('exit', () => finish(null));
      child.stdin.on('error', () => {});
      const send = (m) => child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...m })}\n`);
      send({
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2024-11-05',
          capabilities: {},
          clientInfo: { name: 'contract', version: '0' },
        },
      });
      send({ method: 'notifications/initialized' });
      send({ id: 2, method: 'tools/list' });
    });
expect(skipMcp || mcpTools !== null, 'mcp: tools/list got no answer');
for (const [name, args] of skipMcp ? [] : Object.entries(baseline.mcpTools)) {
  const tool = (mcpTools ?? []).find((t) => t.name === name);
  expect(tool !== undefined, `mcp tool ${name}: missing`);
  for (const a of args) {
    expect(
      Object.keys(tool?.inputSchema?.properties ?? {}).includes(a),
      `mcp tool ${name}: argument ${a} missing`,
    );
  }
}

if (failures.length > 0) {
  for (const f of failures) console.error(`contract: ${f}`);
  process.exit(1);
}
console.log(
  `contract holds: ${baseline.commands.length} commands, ${baseline.rules.length} rules, ${skipMcp ? 'MCP skipped' : `${Object.keys(baseline.mcpTools).length} MCP tools`}`,
);
