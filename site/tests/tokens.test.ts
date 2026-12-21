/**
 * site/src/styles/tokens.shared.css is shared byte for byte with proofback
 * (site/tokens.shared.css there). It changes only together with the version in its
 * first comment, in both repositories; and every colour it and global.css define
 * meets WCAG 2.2 AA on the page in both themes.
 */
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const read = (f: string) => readFileSync(new URL(`../src/styles/${f}`, import.meta.url), 'utf8');
const shared = read('tokens.shared.css');
const global = read('global.css');

/** The SHA-256 of each released version of the file. Add a line for a new version. */
const KNOWN: Record<string, string> = {
  v1: '5d53bfa844c790a91ae9e112ee9b5c98f6effbad0acb236db14d707ca036bea5',
  v2: '9da470c53bbb752b8b9a1a124394c4f734ebda7e031b049946751f3559b3d756',
};

const pipeline = read('pipeline.shared.css');

/** pipeline.shared.css is the design system shared by all four tool sites. */
describe('pipeline.shared.css', () => {
  it('matches the recorded hash for its version (change it in all four repositories together)', () => {
    const version = /^\/\* paper pipeline design system (v\d+)\b/.exec(pipeline)?.[1];
    expect(version).toBe('v6');
    expect(createHash('sha256').update(pipeline).digest('hex')).toBe(
      '79cc925d5ee0217c55cf260a30bb77b00a1a2c2e8b937667a7ad352558359cdb',
    );
  });

  it('is loaded by the layout, which sets its tool and carries the pipeline bar', () => {
    const base = readFileSync(new URL('../src/layouts/Base.astro', import.meta.url), 'utf8');
    expect(base).toContain("import '../styles/pipeline.shared.css';");
    expect(base).toContain('data-tool="overfull"');
    expect(base).toContain('class="pl-bar"');
  });

  it('keeps the page colours in step with the shared page colour', () => {
    expect(global).toMatch(/--paper: #ffffff;/);
    expect(global).toMatch(/--paper: #111a15;/);
  });
});

describe('tokens.shared.css', () => {
  it('matches the hash recorded for the version in its first comment', () => {
    const version = /^\/\* shared tokens (v\d+)\b/.exec(shared)?.[1];
    expect(version, 'the file must start with "/* shared tokens vN"').toBeDefined();
    const hash = createHash('sha256').update(shared).digest('hex');
    expect(
      hash,
      `tokens.shared.css changed without a new version (or ${version} has no recorded hash): ` +
        'raise the version in its first line, copy the file to proofback, and record the hash here',
    ).toBe(KNOWN[version as string]);
  });

  it('is imported by global.css, which no longer defines the shared tokens itself', () => {
    expect(global).toMatch(/@import "\.\/tokens\.shared\.css";/);
    for (const name of ['--ok', '--warn', '--error', '--info', '--focus', '--mono', '--tex'])
      expect(global, name).not.toMatch(new RegExp(`^\\s*${name}:`, 'm'));
    expect(global).toMatch(/--serif: var\(--tex\);/);
    expect(global).not.toMatch(/pencil/);
  });
});

/** The value of `name` in the block that starts at `from` in `css`. */
function token(css: string, from: string, name: string): string {
  const block = css.slice(css.indexOf(from));
  const m = new RegExp(`${name}:\\s*(#[0-9a-fA-F]{6})\\b`).exec(block);
  if (!m) throw new Error(`${name} not found after ${from}`);
  return m[1] as string;
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = Number.parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

describe('contrast (WCAG 2.2 AA)', () => {
  const themes = [
    { name: 'light', shared: ':root {', global: ':root {' },
    { name: 'dark', shared: ':root[data-theme="dark"]', global: ':root[data-theme="dark"]' },
  ];
  for (const t of themes) {
    const paper = token(global, t.global, '--paper');
    it(`${t.name}: link text and underline, status colours and the focus ring`, () => {
      // Link text is the ink (links inherit it); the underline is the slug.
      expect(contrast(token(global, t.global, '--ink'), paper)).toBeGreaterThanOrEqual(4.5);
      expect(contrast(token(global, t.global, '--slug'), paper)).toBeGreaterThanOrEqual(3);
      for (const s of ['--ok', '--warn', '--error', '--info'])
        expect(contrast(token(shared, t.shared, s), paper), s).toBeGreaterThanOrEqual(4.5);
      // A focus indicator is a non-text element: 3:1 against what it sits on.
      expect(contrast(token(shared, t.shared, '--focus'), paper)).toBeGreaterThanOrEqual(3);
    });
  }
});
