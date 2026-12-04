/**
 * The exit codes are written down in several places: the table in docs/guide/cli.md,
 * the `Exit codes:` line of each command's --help, and the AGENTS.md and skills that
 * every project gets. Agents act on the copy in their project, so a stale one sends
 * them the wrong way (v4.0 shipped an AGENTS.md that still said "2 usage or internal
 * error" after internal errors moved to 70). This test reads every statement of exit
 * codes and holds it to the table. Offline: nothing runs but --help.
 */
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { main } from '../src/main.js';
import { memIo, tempDir } from './helpers.js';

const repo = fileURLToPath(new URL('../../../', import.meta.url));
const read = (p: string) => readFileSync(join(repo, p), 'utf8');

/** Code → first word of its meaning, from the `## Exit codes` table of cli.md. */
function table(): Map<number, string> {
  const section =
    read('docs/guide/cli.md')
      .split(/^## Exit codes$/m)[1]
      ?.split(/^## /m)[0] ?? '';
  const rows = [...section.matchAll(/^\| (\d+) \| (\w+)/gm)];
  return new Map(rows.map((m) => [Number(m[1]), (m[2] as string).toLowerCase()]));
}

/** Every "Exit code(s) …" statement in a text, up to the end of its sentence. */
function statements(text: string): string[] {
  const flat = text.replace(/\s*\n\s*/g, ' ');
  return [...flat.matchAll(/Exit codes?:? [^.;]*/g)].map((m) => m[0]);
}

/** The `code meaning` pairs of a statement: "2 usage error" → [2, 'usage']. */
function pairs(statement: string): [number, string][] {
  return [...statement.matchAll(/(?:^|[\s,(])(\d{1,3}) (?:is )?([a-z]+)/g)].map((m) => [
    Number(m[1]),
    m[2] as string,
  ]);
}

async function helpOf(command: string): Promise<string> {
  const io = memIo(tempDir());
  await main([command, '--help'], io);
  return io.stdoutText();
}

async function sources(): Promise<Map<string, string>> {
  const out = new Map<string, string>();
  out.set('shared/agents/AGENTS.md', read('shared/agents/AGENTS.md'));
  for (const skill of readdirSync(join(repo, 'skills'), { withFileTypes: true })) {
    if (skill.isDirectory()) out.set(`skills/${skill.name}`, read(`skills/${skill.name}/SKILL.md`));
  }
  out.set('docs/guide/cli.md', read('docs/guide/cli.md').split(/^## Exit codes$/m)[0] as string);
  for (const c of ['build', 'check', 'cite', 'doctor', 'pages', 'diff', 'guard', 'init']) {
    out.set(`overfull ${c} --help`, await helpOf(c));
  }
  return out;
}

describe('every statement of exit codes agrees with the CLI reference', async () => {
  const codes = table();
  const all = await sources();

  it('reads the table', () => {
    expect([...codes.keys()]).toEqual([0, 1, 2, 70]);
    expect(codes.get(2)).toBe('usage');
    expect(codes.get(70)).toBe('internal');
  });

  it('finds the statements, the shipped AGENTS.md among them', () => {
    expect(statements(all.get('shared/agents/AGENTS.md') as string)).toHaveLength(1);
  });

  it('names only real codes, 2 only for usage errors, and 70 wherever 2 is named', () => {
    const wrong: string[] = [];
    for (const [where, text] of all) {
      for (const s of statements(text)) {
        const found = pairs(s);
        const listed = new Set(found.map(([c]) => c));
        for (const [code, word] of found) {
          if (!codes.has(code)) wrong.push(`${where}: unknown code ${code} in "${s}"`);
          if (code >= 2 && word !== codes.get(code)) wrong.push(`${where}: ${code} is "${word}"`);
        }
        if (/\b2 usage(?: error)? or internal/.test(s)) wrong.push(`${where}: "${s}"`);
        if (listed.has(2) && !listed.has(70)) wrong.push(`${where}: 70 missing from "${s}"`);
      }
    }
    expect(wrong).toEqual([]);
  });
});
