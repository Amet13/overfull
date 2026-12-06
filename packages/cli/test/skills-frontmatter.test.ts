/**
 * Every skill's frontmatter is valid YAML with its folder's name and a description of at
 * most 40 words. Agents load the descriptions of all skills on every turn, and a skill
 * whose frontmatter does not parse (a plain value containing ": ") may not load at all.
 */
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';

const skills = fileURLToPath(new URL('../../../skills/', import.meta.url));
const names = readdirSync(skills).filter((d) => existsSync(join(skills, d, 'SKILL.md')));

describe('skill frontmatter', () => {
  it('finds the skills', () => {
    expect(names.length).toBeGreaterThanOrEqual(10);
  });

  it.each(names)('%s: parses, names itself, describes itself in at most 40 words', (name) => {
    const text = readFileSync(join(skills, name, 'SKILL.md'), 'utf8');
    const front = /^---\n([\s\S]*?)\n---\n/.exec(text)?.[1];
    expect(front, 'frontmatter').toBeDefined();
    const meta = parse(front as string) as { name?: unknown; description?: unknown };
    expect(meta.name).toBe(name);
    expect(typeof meta.description).toBe('string');
    expect((meta.description as string).split(/\s+/).length).toBeLessThanOrEqual(40);
  });
});
