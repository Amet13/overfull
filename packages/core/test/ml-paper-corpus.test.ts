/**
 * Corpus of realistic ML-paper projects (tests/papers/<name>/): each folder holds the
 * sources and an `expected.json` with the profile and the exact problems the venue check
 * must report ("rule file:line"). A false positive or a missed leftover fails here.
 */
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { resolveProfile, venueCheck } from '../src/index.js';

const root = fileURLToPath(new URL('../../../tests/papers/', import.meta.url));

const walk = (d: string): string[] =>
  readdirSync(d).flatMap((n) => {
    const p = join(d, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });

describe('ML paper corpus', () => {
  for (const name of readdirSync(root).filter((n) => statSync(join(root, n)).isDirectory())) {
    it(name, () => {
      const dir = join(root, name);
      const spec = JSON.parse(readFileSync(join(dir, 'expected.json'), 'utf8')) as {
        profile: string;
        problems: string[];
        /** Files the project has but git would ignore (PDF, EPS), by path. */
        extraFiles?: string[];
      };
      const files = walk(dir)
        .map((p) => relative(dir, p).split(sep).join('/'))
        .filter((f) => f !== 'expected.json')
        .concat(spec.extraFiles ?? []);
      const texFiles = files
        .filter((f) => /\.(tex|sty|cls)$/.test(f))
        .map((f) => ({ path: f, content: readFileSync(join(dir, f), 'utf8') }));
      const result = venueCheck(resolveProfile(spec.profile), {
        texFiles,
        files,
        main: 'main.tex',
        now: new Date('2026-06-01'),
      });
      const got = result.problems.map(
        (p) =>
          `${p.rule}${p.location?.file ? ` ${p.location.file}${p.location.line ? `:${p.location.line}` : ''}` : ''}`,
      );
      if (process.env.CORPUS_CAPTURE) {
        writeFileSync(
          join(dir, 'expected.json'),
          `${JSON.stringify({ ...spec, problems: got.sort() }, null, 2)}\n`,
        );
        return;
      }
      expect(got.sort()).toEqual([...spec.problems].sort());
      expect(existsSync(join(dir, 'main.tex'))).toBe(true);
    });
  }
});
