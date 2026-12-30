/** Pure helpers of the browser check: loose-file limits, overfull.yml, tables. */
import { describe, expect, it } from 'vitest';
import { wrapTables } from '../src/lib/tables';
import { readWithinLimits } from '../src/scripts/loose';
import { chooseMain, profileFromConfig } from '../src/scripts/project';

const file = (name: string, text: string) => Object.assign(new Blob([text]), { name });
const limits = { maxEntryBytes: 100, maxTotalBytes: 150 };

describe('readWithinLimits', () => {
  it('reads a file under the limits and counts its bytes', async () => {
    const used = { bytes: 0 };
    const r = await readWithinLimits(file('a.bib', 'x'.repeat(60)), false, used, limits);
    expect(r.ok).toBe(true);
    expect(used.bytes).toBe(60);
  });

  it('skips a file over the per-file limit', async () => {
    const r = await readWithinLimits(file('a.pdf', 'x'.repeat(101)), false, { bytes: 0 }, limits);
    expect(r).toEqual({ ok: false, reason: 'too large (1 MB; the limit is 1 MB)' });
  });

  it('skips a file that would pass the total limit', async () => {
    const used = { bytes: 100 };
    const r = await readWithinLimits(file('b.bib', 'x'.repeat(60)), false, used, limits);
    expect(r.ok).toBe(false);
    expect(used.bytes).toBe(100);
  });

  it('keeps the head and tail of a log over the limit', async () => {
    const text = `HEAD${'.'.repeat(200)}TAIL`;
    const r = await readWithinLimits(file('big.log', text), true, { bytes: 0 }, limits, 10);
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(new TextDecoder().decode(r.data)).toBe(`HEAD${'.'.repeat(6)}\n${'.'.repeat(6)}TAIL`);
    expect(r.note).toMatch(/^big\.log is 1 MB: only its first and last 1 MB were checked\.$/);
  });
});

describe('profileFromConfig', () => {
  it('reads a plain or quoted profile name', () => {
    expect(profileFromConfig('main: main.tex\nprofile: neurips-2026 # venue\n')).toBe(
      'neurips-2026',
    );
    expect(profileFromConfig("profile: 'thesis'")).toBe('thesis');
    expect(profileFromConfig('profile: "paper"\r\n')).toBe('paper');
  });

  it('ignores a mapping, an indented key and a missing key', () => {
    expect(profileFromConfig('profile:\n  extends: paper\n')).toBeUndefined();
    expect(profileFromConfig('venue:\n  profile: paper\n')).toBeUndefined();
    expect(profileFromConfig('main: main.tex\n')).toBeUndefined();
  });
});

describe('wrapTables', () => {
  it('wraps each table in a labelled, focusable region named after its section', () => {
    const html =
      '<h2 id="o">Options &amp; flags</h2><table><tr><td>1</td></tr></table><p>x</p><table><tr><td>2</td></tr></table><h3>Exit</h3><table></table>';
    const out = wrapTables(html);
    expect(out.match(/role="region" tabindex="0"/g)).toHaveLength(3);
    expect(out).toContain('aria-label="Table: Options &amp; flags"><table>');
    expect(out).toContain('aria-label="Table: Options &amp; flags (2)"');
    expect(out).toContain('aria-label="Table: Exit"');
    expect(out).toContain('<h2 id="o">Options &amp; flags</h2>');
  });

  it('never puts markup from a heading into a label', () => {
    const out = wrapTables('<h2>&lt;scr<b></b>ipt&gt; tag</h2><table></table>');
    expect(out).toContain('aria-label="Table: script tag"');
    expect(out).not.toMatch(/aria-label="[^"]*[<>]/);
  });
});

describe('chooseMain', () => {
  const tex = (path: string, text: string) => ({ path, kind: 'tex' as const, text });
  const doc = tex('paper.tex', '\\documentclass{article}\n\\input{main}\n');

  it('passes over a main.tex that is a part of another document', () => {
    expect(chooseMain([tex('main.tex', '\\section{A}'), doc]).main).toBe('paper.tex');
  });

  it('keeps main.tex when it is a document or nothing inputs it', () => {
    expect(chooseMain([tex('main.tex', '\\documentclass{article}'), doc]).main).toBe('main.tex');
    expect(chooseMain([tex('main.tex', '\\section{A}')]).main).toBe('main.tex');
  });
});
