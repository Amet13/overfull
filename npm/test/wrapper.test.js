import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { nativeBinary, plan, target } from '../lib/resolve.js';

const launcher = fileURLToPath(new URL('../bin/overfull.js', import.meta.url));

test('target names', () => {
  assert.equal(target('linux', 'x64'), 'linux-x64');
  assert.equal(target('linux', 'arm64'), 'linux-arm64');
  assert.equal(target('darwin', 'arm64'), 'darwin-arm64');
  assert.equal(target('win32', 'x64'), 'win-x64');
  assert.equal(target('freebsd', 'x64'), null);
  assert.equal(target('linux', 'riscv64'), null);
});

test('OVERFULL_RUST_BIN wins; a missing vendor binary is an error', () => {
  assert.deepEqual(nativeBinary({ OVERFULL_RUST_BIN: '/x/overfull' }), { path: '/x/overfull' });
  assert.match(nativeBinary({}, 'linux', 'x64').error, /no binary for linux-x64/);
  assert.match(nativeBinary({}, 'plan9', 'x64').error, /no overfull binary/);
});

test('engine selection', () => {
  assert.equal(plan({ OVERFULL_RUST_BIN: '/b' }).command, '/b');
  assert.match(plan({ OVERFULL_ENGINE: 'node' }).error, /OVERFULL_NODE_CLI/);
  const node = plan({ OVERFULL_ENGINE: 'node', OVERFULL_NODE_CLI: '/c.cjs' });
  assert.deepEqual(node.args, ['/c.cjs']);
  assert.match(plan({ OVERFULL_ENGINE: 'wasm' }).error, /rust or node/);
});

function fake(body) {
  const dir = mkdtempSync(join(tmpdir(), 'overfull-wrapper-'));
  const path = join(dir, 'overfull');
  writeFileSync(path, `#!/bin/sh\n${body}\n`);
  chmodSync(path, 0o755);
  return path;
}

test('the launcher passes arguments, streams and the exit code through', {
  skip: process.platform === 'win32',
}, () => {
  const bin = fake('echo "out:$*"; echo "err:$1" >&2; exit 7');
  const r = spawnSync(process.execPath, [launcher, 'check', '--json'], {
    encoding: 'utf8',
    env: { ...process.env, OVERFULL_RUST_BIN: bin },
  });
  assert.equal(r.status, 7);
  assert.equal(r.stdout, 'out:check --json\n');
  assert.equal(r.stderr, 'err:check\n');
});

test('the launcher exits 127 with a message when there is no binary', () => {
  const r = spawnSync(process.execPath, [launcher, '--version'], {
    encoding: 'utf8',
    env: { ...process.env, OVERFULL_RUST_BIN: join(tmpdir(), 'no-such-overfull-binary') },
  });
  assert.equal(r.status, 127);
  assert.match(r.stderr, /cannot run/);
});
