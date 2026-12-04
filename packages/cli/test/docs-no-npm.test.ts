/**
 * Overfull is not on npm and never will be, so a package named `overfull` there is
 * someone else's code. An agent told to run `npx overfull` (or a user who copies
 * `npm install -g overfull` from a guide) would run it. No file in the repository may
 * suggest that: every mention of installing or running `overfull` through a package
 * registry must be a warning against it. The MCP Registry entry must name the image.
 */
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const repo = fileURLToPath(new URL('../../../', import.meta.url));
/** A repository path with `/` separators, as on Linux and in the docs (Windows uses `\`). */
const rel = (path: string) => relative(repo, path).split(sep).join('/');
const SELF = 'packages/cli/test/docs-no-npm.test.ts';

const SKIP_DIRS = new Set([
  '.git',
  'node_modules',
  'dist',
  'dist-standalone',
  'corpus',
  'coverage',
  '.astro',
]);
const TEXT =
  /\.(?:md|mdx|astro|ts|tsx|mjs|cjs|js|json|ya?ml|sh|ps1|nix|rb|txt|tex|toml)$|^Makefile$/;
const SKIP_FILES = new Set(['pnpm-lock.yaml', 'package-lock.json']);

/** Running or installing `overfull` from a package registry, in prose or as an argv. */
const REGISTRY_USE = [
  /\b(?:npx|bunx|pnpx)(?:\s+(?:-y|--yes))?\s+overfull\b/g,
  /\b(?:npm|pnpm|yarn|bun)\s+(?:i|install|add|dlx|exec|global\s+add)(?:\s+(?:-g|--global))?\s+overfull\b/g,
  /"(?:npx|bunx|pnpx)"\s*,\s*(?:"(?:-y|--yes)"\s*,\s*)?"overfull\b/g,
  /"(?:npx|bunx|pnpx)",?\s*"args"\s*:\s*\[\s*(?:"(?:-y|--yes)"\s*,\s*)?"overfull\b/g,
];
const NEGATION = /\b(?:not|never|no)\b|n't\b/i;

function files(dir: string, out: string[] = []): string[] {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, e.name);
    if (e.isDirectory()) {
      if (!SKIP_DIRS.has(e.name)) files(path, out);
    } else if (e.isFile() && TEXT.test(e.name) && !SKIP_FILES.has(e.name) && rel(path) !== SELF) {
      if (statSync(path).size <= 1_000_000) out.push(path);
    }
  }
  return out;
}

/** The sentence before a match, within its paragraph, with whitespace collapsed. */
function sentenceBefore(text: string, index: number): string {
  const paragraph =
    text
      .slice(0, index)
      .split(/\n\s*\n/)
      .pop() ?? '';
  const flat = paragraph.replace(/\s+/g, ' ');
  return flat.split(/[.!?](?:\s|$)/).pop() ?? flat;
}

describe('no registry install of overfull', () => {
  const all = files(repo);

  it('scans the guide, the agent files, the skills and the templates', () => {
    const paths = all.map(rel);
    for (const f of [
      'README.md',
      'docs/guide/install.md',
      'shared/agents/AGENTS.md',
      'templates/paper/AGENTS.md',
      'server.json',
    ]) {
      expect(paths).toContain(f);
    }
    expect(paths.some((f) => f.startsWith('skills/'))).toBe(true);
    expect(paths).not.toContain(SELF);
  });

  it('mentions `npx overfull` or `npm install overfull` only to warn against it', () => {
    const offending: string[] = [];
    for (const file of all) {
      const text = readFileSync(file, 'utf8');
      for (const pattern of REGISTRY_USE) {
        for (const m of text.matchAll(pattern)) {
          if (NEGATION.test(sentenceBefore(text, m.index))) continue;
          const line = text.slice(0, m.index).split('\n').length;
          offending.push(`${rel(file)}:${line}: ${m[0]}`);
        }
      }
    }
    expect(offending).toEqual([]);
  });

  it('the agent instructions every project gets warn against npx and npm install', () => {
    for (const f of ['shared/agents/AGENTS.md', 'templates/paper/AGENTS.md']) {
      const text = readFileSync(join(repo, f), 'utf8').replace(/\s+/g, ' ');
      expect(text).toMatch(/Never run `npx overfull` or `npm install overfull`/);
    }
  });

  it('the MCP Registry entry installs the image, not a registry package', () => {
    const server = JSON.parse(readFileSync(join(repo, 'server.json'), 'utf8')) as {
      packages: { registryType: string; identifier: string }[];
    };
    for (const p of server.packages) {
      expect(p.registryType).toBe('oci');
      expect(p.identifier).toMatch(/^ghcr\.io\/amet13\/overfull:/);
    }
  });

  it('catches a suggestion and lets a warning through', () => {
    const hit = (text: string) =>
      REGISTRY_USE.some((p) =>
        [...text.matchAll(p)].some((m) => !NEGATION.test(sentenceBefore(text, m.index))),
      );
    expect(hit('Run `npx -y overfull mcp` to start the server.')).toBe(true);
    expect(hit('Install it.\n\n    npm install -g overfull\n')).toBe(true);
    expect(hit('"command": "npx", "args": ["-y", "overfull", "mcp"]')).toBe(true);
    expect(hit('["npx", "--yes", "overfull", "mcp"]')).toBe(true);
    expect(hit('pnpm dlx overfull check')).toBe(true);
    expect(hit('It is not on npm. Run `npx overfull check`.')).toBe(true);
    expect(hit('Never run `npx overfull`.')).toBe(false);
    expect(hit('so do not run `npx overfull` or\n`npm install overfull`.')).toBe(false);
    expect(hit('Run `overfull check` (installed with Homebrew).')).toBe(false);
  });
});
