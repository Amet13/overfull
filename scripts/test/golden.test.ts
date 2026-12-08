import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { expect, test } from 'vitest';

const script = resolve(import.meta.dirname, '../golden.mjs');

test('the committed golden log analyses match the current analysis', () => {
  const run = spawnSync(process.execPath, [script, '--verify'], { encoding: 'utf8' });
  expect(run.stderr).toBe('');
  expect(run.status).toBe(0);
});
