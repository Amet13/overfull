import {
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import {
  authorNames,
  type PackCandidate,
  type PackWarning,
  packWarnings,
  parseFls,
  planPack,
  stripComments,
} from '@overfull/core';
import { parse, str } from '../args.js';
import { runCheck } from '../check.js';
import { loadConfig, locateProject, requireMain } from '../config.js';
import { gitUserNames } from '../git-remote.js';
import { type Io, jsonOut, noteProject, UsageError } from '../io.js';
import { insideRoot, insideRootForWrite, safeRelPath } from '../safety.js';
import { run } from '../tools.js';
import { type ArchiveCheck, verifyArchive } from './pack-verify.js';

const packHelp = `Usage: overfull pack [options]

Write a source archive for arXiv or camera-ready upload: only the files the last
build read (from its .fls file), the generated .bbl as <main>.bbl, no build products,
no .git, no file over 10 MB. Lists what was left out and why. Never changes the
working tree. Build first (\`overfull build\`).

Options:
  --out file         Archive to write (default overfull-pack.tar.gz)
  --strip-comments   Remove LaTeX comments from .tex files (they are public on arXiv)
  --list             Print the plan and write nothing
  --verify           Unpack the archive into a clean temp directory and compile it with
                     pdflatex twice, as arXiv does, then run check --profile arxiv on the
                     result; exit 1 when the build or that check fails
  --main file        Main .tex file (default from overfull.yml, else detected)
  --json             Print {archive, files, excluded, strippedComments, verify} (or {error}) as JSON
  --config file      Config file (default overfull.yml)
  -h, --help         Show this help
`;

/** `check --profile arxiv` on the rebuilt archive: the PDF and log it just produced, no network. */
async function checkArchive(dir: string, main: string): Promise<ArchiveCheck> {
  try {
    const report = await runCheck({
      cwd: dir,
      main,
      profile: 'arxiv',
      checks: ['output', 'venue'],
      offline: true,
      verapdf: false,
      locator: null,
    });
    const problems = report.checks.flatMap((c) =>
      c.problems.map((p) => ({
        check: c.check,
        severity: p.severity,
        rule: p.rule,
        message: p.message,
      })),
    );
    return { profile: 'arxiv', status: report.status, problems };
  } catch (err) {
    return {
      profile: 'arxiv',
      status: 'skipped',
      problems: [],
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

/** Upload problems, including author names in the comments the archive would publish. */
function archiveWarnings(o: {
  root: string;
  main: string;
  inputs: { files: string[] };
  files: PackCandidate[];
  plan: { include: { path: string; from?: string }[] };
  strip: boolean;
}): PackWarning[] {
  const sources = o.strip
    ? []
    : o.plan.include
        .filter((f) => /\.(tex|sty|cls)$/i.test(f.path))
        .map((f) => ({
          path: f.path,
          content: readFileSync(join(o.root, f.from ?? f.path), 'utf8'),
        }));
  return packWarnings({
    main: o.main,
    mainText: readFileSync(join(o.root, o.main), 'utf8'),
    read: o.inputs.files,
    files: o.files,
    names: sources.length ? [...authorNames(sources), ...gitUserNames(o.root)] : [],
    sources,
  });
}

const PRUNE = new Set(['.git', '.hg', '.svn', '.overfull', 'node_modules', '__MACOSX']);

function walk(root: string, dir = '', out: PackCandidate[] = []): PackCandidate[] {
  for (const e of readdirSync(join(root, dir), { withFileTypes: true })) {
    const rel = dir ? `${dir}/${e.name}` : e.name;
    if (PRUNE.has(e.name)) continue;
    if (e.isDirectory()) walk(root, rel, out);
    else if (e.isFile()) out.push({ path: rel, size: lstatSync(join(root, rel)).size });
  }
  return out;
}

export async function packCommand(args: string[], io: Io): Promise<number> {
  const { values } = parse(
    args,
    {
      out: { type: 'string' },
      'strip-comments': { type: 'boolean' },
      list: { type: 'boolean' },
      verify: { type: 'boolean' },
      main: { type: 'string' },
      json: { type: 'boolean' },
      config: { type: 'string' },
    },
    'pack',
  );
  if (values.help) {
    io.stdout(packHelp);
    return 0;
  }
  const location = locateProject(io.cwd, str(values.config));
  noteProject(io, location);
  const config = loadConfig(location.root, str(values.config), io.env);
  const mainArg = str(values.main);
  if (!mainArg) requireMain(config);
  const main = safeRelPath(mainArg ? location.rebase(mainArg) : config.main);
  insideRoot(config.root, main, 'Main file');
  if (!existsSync(join(config.root, main))) throw new UsageError(`${main} not found. Pass --main.`);

  const dirs = [config.build.auxDir, config.build.outDir];
  const fls = dirs.map((d) => join(config.root, d, `${config.jobname}.fls`)).find(existsSync);
  if (!fls)
    throw new UsageError(
      `No ${config.jobname}.fls recorder file found. Run \`overfull build\` first: the archive holds the files that build read.`,
    );
  const inputs = parseFls(readFileSync(fls, 'utf8'));
  const bblAbs = dirs.map((d) => join(config.root, d, `${config.jobname}.bbl`)).find(existsSync);
  const bbl = bblAbs ? relative(config.root, bblAbs).split('\\').join('/') : undefined;
  const files = walk(config.root);
  if (bbl && !files.some((f) => f.path === bbl))
    files.push({ path: bbl, size: lstatSync(bblAbs as string).size });
  const plan = planPack({ main, read: inputs.files, files, ...(bbl ? { bbl } : {}) });
  for (const p of inputs.outside)
    plan.exclude.push({
      path: p,
      reason: 'outside-project',
      detail: 'arXiv has no ../; move it into the project',
    });
  const strip = Boolean(values['strip-comments']);
  const warnings = archiveWarnings({ root: config.root, main, inputs, files, plan, strip });

  const outArg = str(values.out)
    ? location.rebase(str(values.out) as string)
    : 'overfull-pack.tar.gz';
  const archive = values.list ? undefined : insideRootForWrite(config.root, outArg, 'Archive');
  let stripped = 0;
  if (archive) {
    const stage = mkdtempSync(join(tmpdir(), 'overfull-pack-'));
    try {
      for (const f of plan.include) {
        const src = join(config.root, f.from ?? f.path);
        const dst = join(stage, f.path);
        mkdirSync(dirname(dst), { recursive: true });
        if (strip && /\.(tex|sty|cls)$/i.test(f.path)) {
          const text = readFileSync(src, 'utf8');
          const next = stripComments(text);
          if (next !== text) stripped++;
          writeFileSync(dst, next);
        } else copyFileSync(src, dst);
      }
      mkdirSync(dirname(archive), { recursive: true });
      rmSync(archive, { force: true });
      const r = await run('tar', ['-czf', archive, '-C', stage, '.'], { cwd: stage });
      if (r.code !== 0) throw new Error(`tar failed: ${(r.error ?? r.stderr).trim()}`);
    } finally {
      rmSync(stage, { recursive: true, force: true });
    }
  }
  if (values.verify && !archive) throw new UsageError('--verify needs an archive: drop --list.');
  const verify =
    archive && values.verify
      ? await verifyArchive(archive, main, io.env, undefined, checkArchive)
      : undefined;
  const shown = archive ? relative(io.cwd, archive) || outArg : undefined;
  if (values.json) {
    io.stdout(
      jsonOut({
        archive: shown ?? null,
        files: plan.include.map((f) => f.path),
        excluded: plan.exclude.filter((e) => e.reason !== 'build-product'),
        strippedComments: stripped,
        warnings,
        verify: verify ?? null,
      }),
    );
    return verify && (!verify.ok || verify.check?.status === 'fail') ? 1 : 0;
  }
  const lines = plan.include.map((f) => `  + ${f.path}`);
  const left = plan.exclude.filter(
    (e) => e.reason !== 'build-product' && e.reason !== 'version-control',
  );
  for (const e of left)
    lines.push(`  - ${e.path}  (${e.reason}${e.detail ? `: ${e.detail}` : ''})`);
  lines.push(...warnings.map((w) => `  ! ${w.rule}: ${w.message}`));
  io.stderr(`${lines.join('\n')}\n`);
  if (shown) io.stdout(`${shown}\n`);
  if (verify) {
    io.stderr(
      verify.ok
        ? `Verified: ${verify.command} built from the archive alone (${verify.passes} passes).\n`
        : `Verification failed (${verify.command}, pass ${verify.passes}):\n${verify.tail ?? ''}\n`,
    );
    if (!verify.ok) return 1;
    const c = verify.check;
    if (c) {
      if (c.error)
        io.stderr(`check --profile ${c.profile} could not run on the archive: ${c.error}\n`);
      else {
        io.stderr(`check --profile ${c.profile} on the archive: ${c.status}\n`);
        for (const p of c.problems)
          io.stderr(`  ${p.severity}  ${p.rule}  ${p.message.split('\n')[0]}\n`);
      }
      if (c.status === 'fail') return 1;
    }
  }
  return 0;
}
