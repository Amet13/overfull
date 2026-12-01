/** review-records-in-source through `overfull check`: the file list, round files and the config key. */
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { runCheck } from '../src/check.js';
import { loadConfig } from '../src/config.js';
import { UsageError } from '../src/io.js';

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

function project(yml = ''): string {
  const dir = mkdtempSync(join(tmpdir(), 'overfull-review-records-'));
  dirs.push(dir);
  writeFileSync(
    join(dir, 'main.tex'),
    '\\documentclass{article}\n\\begin{document}x\\end{document}\n',
  );
  mkdirSync(join(dir, '.proofback', 'rounds'), { recursive: true });
  writeFileSync(
    join(dir, '.proofback', 'rounds', 'r1.json'),
    JSON.stringify({
      round: { anonymized: false },
      items: [{ author: 'Jane Doe', untrusted_reviewer_text: 'secret' }],
    }),
  );
  mkdirSync(join(dir, 'notes'));
  writeFileSync(join(dir, 'notes', 'reviews.md'), 'R1.1 secret\n');
  if (yml) writeFileSync(join(dir, 'overfull.yml'), yml);
  return dir;
}

const run = (dir: string, profile?: string) =>
  runCheck({
    cwd: dir,
    checks: ['venue'],
    offline: true,
    env: { PATH: process.env.PATH },
    ...(profile ? { profile } : {}),
  });

const records = (r: Awaited<ReturnType<typeof run>>) =>
  r.checks.flatMap((c) => c.problems).filter((p) => p.rule === 'review-records-in-source');

describe('review-records-in-source (CLI)', () => {
  it('reads the project and the round files; an anonymous profile makes a named round an error', async () => {
    const arxiv = records(await run(project(), 'arxiv'));
    expect(arxiv.map((p) => [p.location?.file, p.severity])).toEqual([
      ['.proofback/', 'warning'],
      ['notes/reviews.md', 'warning'],
    ]);
    const blind = records(await run(project(), 'aaai-2027'));
    expect(blind.find((p) => p.location?.file === '.proofback/')?.severity).toBe('error');
    expect(JSON.stringify(blind)).not.toMatch(/Jane Doe|secret/);
  });

  it('venue.reviewRecords: ignore turns it off; another value is a usage error', async () => {
    expect(
      records(await run(project('profile: arxiv\nvenue:\n  reviewRecords: ignore\n'))),
    ).toEqual([]);
    expect(() => loadConfig(project('venue:\n  reviewRecords: maybe\n'))).toThrow(UsageError);
  });
});
