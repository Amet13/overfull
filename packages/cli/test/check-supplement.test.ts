/** `overfull check --supplement`: a folder and a zip, the rules and the size limit. */
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { deflateRawSync } from 'node:zlib';
import { afterEach, describe, expect, it } from 'vitest';
import { runCheck } from '../src/check.js';
import { readSupplement, readZip } from '../src/supplement.js';

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

function project(): string {
  const dir = mkdtempSync(join(tmpdir(), 'overfull-supplement-'));
  dirs.push(dir);
  writeFileSync(
    join(dir, 'main.tex'),
    '\\documentclass{article}\n\\begin{document}x\\end{document}\n',
  );
  return dir;
}

/** A zip with deflated entries, written by hand so the test needs no tool. */
function zip(files: Record<string, string>): Buffer {
  const parts: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const [name, text] of Object.entries(files)) {
    const raw = Buffer.from(text);
    const data = deflateRawSync(raw);
    const n = Buffer.from(name);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(8, 8);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(raw.length, 22);
    local.writeUInt16LE(n.length, 26);
    const cen = Buffer.alloc(46);
    cen.writeUInt32LE(0x02014b50, 0);
    cen.writeUInt16LE(8, 10);
    cen.writeUInt32LE(data.length, 20);
    cen.writeUInt32LE(raw.length, 24);
    cen.writeUInt16LE(n.length, 28);
    cen.writeUInt32LE(offset, 42);
    parts.push(local, n, data);
    central.push(cen, n);
    offset += 30 + n.length + data.length;
  }
  const cd = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(central.length / 2, 10);
  end.writeUInt32LE(cd.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, cd, end]);
}

const run = (dir: string, extra: object) =>
  runCheck({ cwd: dir, checks: ['venue'], offline: true, ...extra });
const supplementRules = (r: Awaited<ReturnType<typeof run>>) =>
  r.checks.flatMap((c) => c.problems).filter((p) => p.rule.startsWith('supplement-'));

describe('check --supplement', () => {
  it('reports forbidden entries, a missing README and author data in a folder', async () => {
    const dir = project();
    const sup = join(dir, 'sup');
    mkdirSync(join(sup, '.git'), { recursive: true });
    writeFileSync(join(sup, '.DS_Store'), 'x');
    writeFileSync(
      join(sup, 'train.py'),
      '# Author: Jane Doe\nroot = "/home/jdoe/data/"\n# mail jane@uni.edu\n',
    );
    const r = await run(dir, { supplement: 'sup', supplementAuthors: ['Jane Doe'] });
    const found = supplementRules(r);
    expect(found.map((p) => p.rule)).toEqual(
      expect.arrayContaining([
        'supplement-forbidden-entry',
        'supplement-no-readme',
        'supplement-anonymity',
      ]),
    );
    const anon = found.filter((p) => p.rule === 'supplement-anonymity');
    expect(anon.map((p) => p.location)).toEqual([
      { file: 'train.py', line: 1 },
      { file: 'train.py', line: 2 },
      { file: 'train.py', line: 3 },
    ]);
  });

  it('is quiet for a clean supplement and does nothing without the flag', async () => {
    const dir = project();
    mkdirSync(join(dir, 'sup'));
    writeFileSync(join(dir, 'sup', 'README.md'), 'Run train.py\n');
    writeFileSync(join(dir, 'sup', 'train.py'), 'print(1)\n');
    expect(supplementRules(await run(dir, { supplement: 'sup' }))).toEqual([]);
    expect(supplementRules(await run(dir, {}))).toEqual([]);
  });

  it('reads a zip and applies the size limit', async () => {
    const dir = project();
    writeFileSync(
      join(dir, 'sup.zip'),
      zip({
        'p/README.md': 'hi\n',
        'p/a.py': `x = 1\n${'#'.repeat(2_000_000)}`,
        'p/.DS_Store': 'x',
      }),
    );
    const r = await run(dir, { supplement: 'sup.zip', supplementMaxMb: 1 });
    const rules = supplementRules(r).map((p) => p.rule);
    expect(rules).toContain('supplement-too-large');
    expect(rules).toContain('supplement-forbidden-entry');
    expect(rules).not.toContain('supplement-no-readme');
    expect(r.status).toBe('fail');
  });

  it('says so when the supplement cannot be opened', async () => {
    const dir = project();
    writeFileSync(join(dir, 'bad.zip'), 'not a zip');
    const missing = supplementRules(await run(dir, { supplement: 'nope.zip' }));
    expect(missing[0]).toMatchObject({ rule: 'supplement-unreadable', severity: 'error' });
    const bad = readSupplement(join(dir, 'bad.zip'));
    expect('problem' in bad).toBe(true);
    expect(() => readZip(Buffer.from('x'.repeat(40)))).toThrow(/not a zip/);
  });
});
