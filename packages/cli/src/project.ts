import {
  closeSync,
  constants,
  type Dirent,
  existsSync,
  fstatSync,
  openSync,
  readdirSync,
  readFileSync,
  realpathSync,
  statSync,
} from 'node:fs';
import { basename, join, relative, sep } from 'node:path';
import type { TexFile } from '@overfull/core';
import { UsageError } from './io.js';
import { insideRootOrUndefined } from './safety.js';

/** Folders that never hold the paper: version control, dependencies, tool caches. */
const SKIP_DIRS = new Set([
  '.git',
  'node_modules',
  '.overfull',
  '_minted',
  'dist',
  '.github',
  '.agents',
  '.claude',
  '__pycache__',
  '.venv',
  '.tox',
  '.nox',
  '.mypy_cache',
  '.pytest_cache',
  '.ruff_cache',
  '.ipynb_checkpoints',
  '.Rproj.user',
  '.direnv',
]);

/** Most directory entries the walk looks at; beyond it the listing is `truncated`. */
export const MAX_ENTRIES = 20000;

export interface ProjectFiles {
  /** Project files relative to the root, forward slashes, sorted. */
  files: string[];
  /** The walk stopped at `MAX_ENTRIES`: files in the deepest folders may be missing. */
  truncated: boolean;
}

/** A Python virtualenv (any name) or a conda environment. */
const isEnvironment = (entries: { name: string }[]) =>
  entries.some((e) => e.name === 'pyvenv.cfg' || e.name === 'conda-meta');

/**
 * Project files, skipping VCS, dependencies, environments and caches. The walk goes
 * level by level (the files of a folder, then its folders, hidden ones last), so a big
 * folder of data cannot hide the sources next to the main file, and it stops after
 * `maxEntries` entries with `truncated` set. Symlinked directories are not followed,
 * and symlinked files are listed only when they point inside the project.
 */
export function listProjectFiles(
  root: string,
  { maxEntries = MAX_ENTRIES }: { maxEntries?: number } = {},
): ProjectFiles {
  const files: string[] = [];
  let realRoot = root;
  try {
    realRoot = realpathSync(root);
  } catch {
    /* keep root */
  }
  let seen = 0;
  const queue = [root];
  for (let dir = queue.shift(); dir !== undefined; dir = queue.shift()) {
    const entries = readEntries(dir);
    if (dir !== root && isEnvironment(entries)) continue;
    const dirs: string[] = [];
    for (const entry of entries) {
      if (++seen > maxEntries) return { files: files.sort(), truncated: true };
      const full = join(dir, entry.name);
      const kind = kindOf(full, entry, realRoot);
      if (kind === 'dir' && !SKIP_DIRS.has(entry.name)) dirs.push(full);
      else if (kind === 'file') files.push(relative(root, full).split(sep).join('/'));
    }
    const hidden = (p: string) => basename(p).startsWith('.');
    queue.push(...dirs.filter((d) => !hidden(d)), ...dirs.filter(hidden));
  }
  return { files: files.sort(), truncated: false };
}

/** The project's file paths (see `listProjectFiles`). */
export function listFiles(root: string): string[] {
  return listProjectFiles(root).files;
}

function readEntries(dir: string): Dirent[] {
  try {
    return readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
      a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
    );
  } catch {
    return [];
  }
}

/** A directory to walk, a file to list, or neither (a link out of the project, a broken link). */
function kindOf(full: string, entry: Dirent, realRoot: string): 'dir' | 'file' | 'skip' {
  if (!entry.isSymbolicLink()) return entry.isDirectory() ? 'dir' : 'file';
  try {
    if (statSync(full).isDirectory()) return 'skip';
    return insideRootOrUndefined(realRoot, realpathSync(full)) ? 'file' : 'skip';
  } catch {
    return 'skip';
  }
}

/** latexdiff output (`main-diff1a2b3c4.tex`) and Overfull's own diff files are not the paper. */
export function isDiffArtifact(path: string): boolean {
  const name = path.split('/').pop() ?? path;
  return name.startsWith('overfull-diff') || /-diff[0-9a-f]{4,40}\.tex$/i.test(name);
}

/** Largest source file read for the venue checks. */
export const MAX_TEX_BYTES = 20 * 1024 * 1024;

/**
 * Reads the project's .tex/.sty/.cls files. Non-regular files (FIFOs, sockets,
 * devices, which could block or never end) and files over MAX_TEX_BYTES are
 * skipped and listed in `skipped` with the reason.
 */
export function readTexFiles(
  root: string,
  files: string[],
  skipped: { path: string; reason: string }[] = [],
): TexFile[] {
  const out: TexFile[] = [];
  for (const path of files) {
    if (!/\.(tex|sty|cls)$/i.test(path) || isDiffArtifact(path)) continue;
    const abs = join(root, path);
    // Check and read through one descriptor, so the file cannot change in between.
    // O_NONBLOCK: opening a named pipe must not wait for a writer (it is then skipped).
    let fd: number;
    try {
      fd = openSync(abs, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0));
    } catch {
      continue;
    }
    try {
      const st = fstatSync(fd);
      if (!st.isFile()) {
        skipped.push({ path, reason: 'not a regular file' });
        continue;
      }
      if (st.size > MAX_TEX_BYTES) {
        skipped.push({ path, reason: `larger than ${MAX_TEX_BYTES / 1024 / 1024} MB` });
        continue;
      }
      out.push({ path, content: readFileSync(fd, 'utf8') });
    } catch (err) {
      skipped.push({ path, reason: err instanceof Error ? err.message : String(err) });
    } finally {
      closeSync(fd);
    }
  }
  return out;
}

/**
 * Reads a file when it exists. A path that exists but is not a regular file
 * (a directory named `main.log`, a FIFO) is a usage error with a clear message,
 * never a hang or an internal error.
 */
export function readIfExists(path: string): string | undefined {
  if (!existsSync(path)) return undefined;
  requireRegularFile(path);
  return readFileSync(path, 'utf8');
}

/** Throws a UsageError unless `path` is a regular file. */
export function requireRegularFile(path: string): void {
  let st: ReturnType<typeof statSync>;
  try {
    st = statSync(path);
  } catch (err) {
    throw new UsageError(
      `Cannot read ${path}: ${err instanceof Error ? err.message : String(err)}`,
    );
  }
  if (!st.isFile()) {
    throw new UsageError(
      `${path} is not a file (${st.isDirectory() ? 'it is a directory' : 'it is a pipe, socket or device'}).`,
    );
  }
}

/**
 * Main .aux plus aux files of `\include`d chapters (which the main aux pulls in
 * via \@input, relative to the aux directory). Paths outside the project are ignored.
 */
export function readAux(root: string, jobname: string, auxDir = '.'): string | undefined {
  const dir = join(root, auxDir);
  const mainPath = insideRootOrUndefined(root, join(dir, `${jobname}.aux`));
  const main = mainPath ? readIfExists(mainPath) : undefined;
  if (main === undefined) return undefined;
  const parts = [main];
  for (const m of main.matchAll(/\\@input\{([^}]+\.aux)\}/g)) {
    const p = insideRootOrUndefined(root, join(dir, m[1] as string));
    const extra = p ? readIfExists(p) : undefined;
    if (extra) parts.push(extra);
  }
  return parts.join('\n');
}

export interface MainDetection {
  /** The chosen main file, or undefined when there is none or it is ambiguous. */
  main?: string;
  /** How it was found. */
  how?: 'main.tex' | 'only document' | 'matching build output';
  /** Every root-level .tex file with an uncommented \\documentclass. */
  candidates: string[];
}

/**
 * Finds the main file when nothing names it: `main.tex` if present, else the
 * root-level .tex files with an uncommented `\documentclass`. One candidate is
 * the main file. Several: the one with a matching .log or .pdf (in the root or
 * the given output directories), if exactly one has; otherwise `main` is
 * undefined and `candidates` lists them.
 */
export function detectMain(root: string, outputDirs: string[] = ['.']): MainDetection {
  if (isRegular(join(root, 'main.tex')))
    return { main: 'main.tex', how: 'main.tex', candidates: [] };
  let names: string[];
  try {
    names = readdirSync(root).sort();
  } catch {
    return { candidates: [] };
  }
  const candidates: string[] = [];
  for (const name of names) {
    if (!/\.tex$/i.test(name) || isDiffArtifact(name)) continue;
    const abs = join(root, name);
    // Check and read through one descriptor, so the file cannot be swapped
    // between the size check and the read.
    let fd: number | undefined;
    try {
      fd = openSync(abs, 'r');
      const st = fstatSync(fd);
      if (!st.isFile() || st.size > MAX_TEX_BYTES) continue;
      const text = readFileSync(fd, 'utf8').replace(/(^|[^\\])%.*$/gm, '$1');
      if (/\\documentclass\b/.test(text)) candidates.push(name);
    } catch {
      /* unreadable: not a candidate */
    } finally {
      if (fd !== undefined) closeSync(fd);
    }
  }
  if (candidates.length === 1)
    return { main: candidates[0] as string, how: 'only document', candidates };
  if (candidates.length > 1) {
    const built = candidates.filter((c) => {
      const stem = c.replace(/\.tex$/i, '');
      return outputDirs.some((d) =>
        ['log', 'pdf'].some((ext) => isRegular(join(root, d, `${stem}.${ext}`))),
      );
    });
    if (built.length === 1)
      return { main: built[0] as string, how: 'matching build output', candidates };
  }
  return { candidates };
}

function isRegular(path: string): boolean {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

/** The usage error for several possible main files. */
export function ambiguousMainError(candidates: string[]): UsageError {
  const first = candidates[0] ?? 'paper.tex';
  return new UsageError(
    `More than one .tex file here has a \\documentclass: ${candidates.join(', ')}.\n` +
      `Say which is the main file: \`overfull check --main ${first}\`, or set \`main: ${first}\` in overfull.yml.`,
  );
}

/** Most figure files read for the metadata check, and the size limit of each. */
const MAX_IMAGES = 200;
const MAX_IMAGE_BYTES = 8 * 1024 * 1024;

/** The PNG, JPEG and PDF figures in the project (not the built PDF), for `anonymity-image-metadata`. */
export function readImages(
  root: string,
  files: string[],
  exclude: string,
): { path: string; bytes: Uint8Array }[] {
  const out: { path: string; bytes: Uint8Array }[] = [];
  for (const path of files) {
    if (out.length >= MAX_IMAGES) break;
    if (path === exclude || !/\.(png|jpe?g|pdf)$/i.test(path)) continue;
    try {
      const abs = join(root, path);
      const st = statSync(abs);
      if (!st.isFile() || st.size > MAX_IMAGE_BYTES) continue;
      out.push({ path, bytes: readFileSync(abs) });
    } catch {
      /* unreadable figure: skipped */
    }
  }
  return out;
}
