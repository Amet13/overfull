import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { run } from '../tools.js';

export interface VerifyResult {
  ok: boolean;
  /** The command arXiv-style compilation ran, e.g. `pdflatex main.tex`. */
  command: string;
  passes: number;
  /** Last lines of the engine output when it failed (or could not start). */
  tail?: string;
  /** What `check --profile arxiv` found in the rebuilt archive (only when the build worked). */
  check?: ArchiveCheck;
}

export interface ArchiveCheck {
  profile: string;
  status: string;
  problems: { check: string; severity: string; rule: string; message: string }[];
  /** Set when the check itself could not run. */
  error?: string;
}

/** Runs after a successful rebuild, with the unpacked directory, before it is deleted. */
export type AfterBuild = (dir: string, main: string) => Promise<ArchiveCheck>;

const PASSES = 2;

/**
 * Unpacks `archive` into a fresh temp directory and compiles `main` the way arXiv
 * does: the archive alone, `pdflatex` run twice, no bibtex (the `.bbl` is in the
 * archive), no network. Never touches the project. A missing or erroring
 * engine is a failed verification, not an exception.
 */
export async function verifyArchive(
  archive: string,
  main: string,
  env: Record<string, string | undefined>,
  timeoutMs = 300_000,
  afterBuild?: AfterBuild,
): Promise<VerifyResult> {
  const command = `pdflatex ${main}`;
  const dir = mkdtempSync(join(tmpdir(), 'overfull-verify-'));
  try {
    const x = await run('tar', ['-xzf', archive, '-C', dir], { cwd: dir });
    if (x.code !== 0)
      return { ok: false, command, passes: 0, tail: (x.error ?? x.stderr).trim().slice(-800) };
    const pdf = main.replace(/\.tex$/i, '.pdf');
    let last = '';
    for (let pass = 1; pass <= PASSES; pass++) {
      const r = await run(
        'pdflatex',
        ['-interaction=nonstopmode', '-halt-on-error', '-file-line-error', main],
        { cwd: dir, env, timeoutMs },
      );
      last = r.error ?? `${r.stdout}\n${r.stderr}`;
      if (r.code !== 0 || r.error) return { ok: false, command, passes: pass, tail: tailOf(last) };
    }
    if (!existsSync(join(dir, pdf)))
      return { ok: false, command, passes: PASSES, tail: `${pdf} was not produced` };
    const check = afterBuild ? await afterBuild(dir, main) : undefined;
    return { ok: true, command, passes: PASSES, ...(check ? { check } : {}) };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function tailOf(text: string): string {
  const lines = text
    .split(/\r?\n/)
    .map((l) => l.trimEnd())
    .filter(Boolean);
  const bang = lines.findIndex((l) => /^!|:\d+: /.test(l));
  const from = bang >= 0 ? bang : Math.max(0, lines.length - 8);
  return lines.slice(from, from + 8).join('\n');
}
