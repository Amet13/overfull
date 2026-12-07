import {
  closeSync,
  constants,
  existsSync,
  fstatSync,
  openSync,
  readFileSync,
  writeFileSync,
} from 'node:fs';
import { applyEdits, type Edit, type Patch, type Problem, proposeFixes } from '@overfull/core';
import { parse, str } from '../args.js';
import { runCheck } from '../check.js';
import { locateProject } from '../config.js';
import { type Io, jsonOut, noteProject, UsageError } from '../io.js';
import { renderReport } from '../report.js';
import { insideRoot } from '../safety.js';
import { run } from '../tools.js';

const fixHelp = `Usage: overfull fix [options]

Shows the changes that fix what the build log reports, as a diff, and writes
nothing. With --apply it writes them. Only mechanical edits of .tex files are
made (today: an unescaped & or _ in running text); a .bib file is never touched.
Build first, so the log is current, and check again after --apply.

Options:
  --apply         Write the changes. Refuses a file with uncommitted changes in git
                  (unless --force); outside git, saves each file as <file>.orig first
  --force         With --apply: write even over uncommitted changes
  --rule id       Only fix the problems of this rule (repeat it or use commas)
  --html          Print the report as an HTML page with a "Proposed fixes" section
  --json          Print {patches, skipped, applied, remaining} (or {error}) as JSON
  --main file     Main .tex file (default from overfull.yml, else detected)
  --log file      Build log (default <jobname>.log)
  --config file   Config file (default overfull.yml)
  -h, --help      Show this help

Exit codes: 0 no error is left once the changes are made, 1 errors are left
(or nothing could be fixed), 2 usage error, 70 internal error.
`;

/**
 * The file's text, or undefined for anything but a regular file inside the project. The
 * file is opened without following a symlink and checked through the open handle, so it
 * cannot change between the check and the read.
 */
function readSource(root: string, file: string): string | undefined {
  let fd: number | undefined;
  try {
    const abs = insideRoot(root, file, 'File');
    fd = openSync(abs, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
    return fstatSync(fd).isFile() ? readFileSync(fd, 'utf8') : undefined;
  } catch {
    return undefined;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

/** The mechanical fixes for `problems` (nothing is written), reading sources inside `root`. */
export function proposeFor(root: string, problems: Problem[]) {
  return proposeFixes(problems, (f) => readSource(root, f));
}

/** Refuses to write over uncommitted changes, or tells that there is no git to ask. */
async function guardFiles(root: string, files: string[], io: Io): Promise<'git' | 'no-git'> {
  const top = await run('git', ['rev-parse', '--is-inside-work-tree'], { cwd: root, env: io.env });
  if (top.code !== 0 || top.stdout.trim() !== 'true') return 'no-git';
  const dirty: string[] = [];
  for (const file of files) {
    const r = await run('git', ['status', '--porcelain', '--', file], { cwd: root, env: io.env });
    if (r.code === 0 && r.stdout.trim()) dirty.push(file);
  }
  if (dirty.length)
    throw new UsageError(
      `${dirty.join(', ')} ${dirty.length === 1 ? 'has' : 'have'} uncommitted changes. Commit or stash them so \`git checkout\` can undo this, or use --force.`,
    );
  return 'git';
}

/** Writes the edits of each file; every edit of a file fits or the file is left alone. */
function writeEdits(root: string, edits: Edit[], keepCopy: boolean): string[] {
  const byFile = new Map<string, Edit[]>();
  for (const e of edits) byFile.set(e.file, [...(byFile.get(e.file) ?? []), e]);
  const plan: { abs: string; text: string; was: string; file: string }[] = [];
  for (const [file, list] of byFile) {
    const was = readSource(root, file);
    const text = was === undefined ? undefined : applyEdits(was, list);
    if (was === undefined || text === undefined)
      throw new UsageError(`${file} changed since the build log was written; build again.`);
    if (keepCopy && existsSync(insideRoot(root, `${file}.orig`, 'File')))
      throw new UsageError(`${file}.orig exists; move it away or put the project under git.`);
    plan.push({ abs: insideRoot(root, file, 'File'), text, was, file });
  }
  for (const p of plan) {
    if (keepCopy) writeFileSync(insideRoot(root, `${p.file}.orig`, 'File'), p.was);
    writeFileSync(p.abs, p.text);
  }
  return plan.map((p) => p.file);
}

export async function fixCommand(args: string[], io: Io): Promise<number> {
  const { values, positionals } = parse(
    args,
    {
      apply: { type: 'boolean' },
      force: { type: 'boolean' },
      rule: { type: 'string', multiple: true },
      json: { type: 'boolean' },
      html: { type: 'boolean' },
      main: { type: 'string' },
      log: { type: 'string' },
      config: { type: 'string' },
    },
    'fix',
  );
  if (values.help) {
    io.stdout(fixHelp);
    return 0;
  }
  if (positionals.length)
    throw new UsageError(`fix takes no files (got "${positionals[0]}"). Use --main to pick one.`);
  if (values.force && !values.apply) throw new UsageError('--force goes with --apply');
  const only = ((values.rule as string[] | undefined) ?? [])
    .flatMap((v) => v.split(','))
    .map((v) => v.trim())
    .filter(Boolean);
  const location = locateProject(io.cwd, str(values.config));
  const root = location.root;
  noteProject(io, location);
  const main = str(values.main);
  const log = str(values.log);
  const report = await runCheck({
    cwd: root,
    env: io.env,
    checks: ['build'],
    offline: true,
    verapdf: false,
    ...(str(values.config) ? { config: str(values.config) as string } : {}),
    ...(main ? { main: location.rebase(main) } : {}),
    ...(log ? { log: location.rebase(log) } : {}),
  });
  const problems = report.checks
    .flatMap((c) => c.problems)
    .filter((p) => only.length === 0 || only.includes(p.rule));
  const { patches, skipped, fixed } = proposeFor(root, problems);
  const remaining = problems.filter((p) => p.severity === 'error' && !fixed.includes(p)).length;
  let applied = false;
  if (values.apply && patches.length) {
    const files = [...new Set(patches.map((p) => p.file))];
    const mode = values.force ? 'no-git' : await guardFiles(root, files, io);
    const copies = values.force ? false : mode === 'no-git';
    writeEdits(
      root,
      patches.flatMap((p) => p.edits),
      copies,
    );
    applied = true;
  }
  if (values.json && values.html)
    throw new UsageError('Choose one output format, not --json and --html');
  if (values.html) {
    io.stdout(renderReport(report, 'html', { cwd: root, env: io.env, fixes: patches }));
  } else if (values.json) {
    io.stdout(
      jsonOut({
        patches: patches.map(({ rule, file, line, diff }) => ({ rule, file, line, diff, applied })),
        skipped,
        applied,
        remaining,
      }),
    );
  } else {
    io.stdout(human(patches, skipped, applied, remaining));
  }
  return remaining === 0 && (patches.length > 0 || problems.length === 0) ? 0 : 1;
}

function human(
  patches: Patch[],
  skipped: { rule: string; reason: string; count: number }[],
  applied: boolean,
  remaining: number,
): string {
  const out: string[] = [];
  for (const p of patches) out.push(`${p.rule}: ${p.file}:${p.line}\n${p.diff}`);
  if (!patches.length) out.push('Nothing to fix by machine.\n');
  else if (applied)
    out.push(
      `Changed ${new Set(patches.map((p) => p.file)).size} file(s). Build again, then run \`overfull check\`.\n`,
    );
  else
    out.push(
      `${patches.length} change(s) proposed. Nothing was written; run with --apply to write them.\n`,
    );
  for (const s of skipped) out.push(`Not fixed: ${s.count} × ${s.rule}: ${s.reason}\n`);
  if (remaining)
    out.push(`${remaining} error(s) have no mechanical fix. \`overfull check\` lists them.\n`);
  return out.join('\n');
}
