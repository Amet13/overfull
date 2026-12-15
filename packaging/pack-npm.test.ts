import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { manifest, parseBins, stage, TARGETS } from './pack-npm.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));

describe('pack-npm', () => {
  it('parses --bin pairs and rejects bad ones', () => {
    expect(parseBins(['linux-x64=/a', 'win-x64=/b.exe']).get('win-x64')).toBe('/b.exe');
    expect(() => parseBins(['plan9-x64=/a'])).toThrow(/target/);
    expect(() => parseBins(['linux-x64'])).toThrow(/target/);
    expect(() => parseBins(['linux-x64=/a', 'linux-x64=/b'])).toThrow(/twice/);
  });

  it('keeps the launcher manifest and sets the release version', () => {
    const base = JSON.parse(readFileSync(join(root, 'npm/package.json'), 'utf8'));
    const m = JSON.parse(manifest(base, '4.9.1'));
    expect(m.version).toBe('4.9.1');
    expect(m.bin.overfull).toBe('bin/overfull.js');
    expect(m.private).toBe(true);
    expect(() => manifest(base, '4.9')).toThrow(/version/);
  });

  it('stages the launcher and the binaries', () => {
    const dir = mkdtempSync(join(tmpdir(), 'pack-npm-test-'));
    const fakeBin = join(dir, 'fake');
    writeFileSync(fakeBin, 'x');
    const out = join(dir, 'pkg');
    mkdirSync(out);
    stage(
      root,
      out,
      '4.9.1',
      new Map([
        ['linux-x64', fakeBin],
        ['win-x64', fakeBin],
      ]),
    );
    for (const f of [
      'bin/overfull.js',
      'lib/resolve.js',
      'package.json',
      'vendor/linux-x64/overfull',
      'vendor/win-x64/overfull.exe',
    ]) {
      expect(existsSync(join(out, f)), f).toBe(true);
    }
    expect(TARGETS).toContain('darwin-arm64');
  });
});
