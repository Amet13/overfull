/**
 * `overfull guard --after <harness>`: the hook that runs after every tool call of an agent
 * and catches .bib entries written without the file tools: a shell `cat >> refs.bib`, a
 * script, a download. The pre-tool hook (`--hook`) sees only the file tools, and Overfull
 * does not parse shell, so this one looks at the files instead.
 *
 * It keeps a snapshot of the project's .bib files (size and modification time, and a hash
 * of each entry) in the user cache directory, outside the project. After a tool call, a
 * file whose size and time are unchanged is not read; one that changed is parsed, and its
 * entries that are new since the snapshot and were not added by `overfull cite` (no valid
 * `x-overfull` marker) are reported to the agent, once. The first run only takes the
 * snapshot. The pre-commit guard (`guard --staged`) still decides what is committed.
 *
 * Like `--hook`, it never breaks the agent's tools: outside an Overfull project, with an
 * unreadable payload or config, or on any error it prints nothing.
 */

import { createHash } from 'node:crypto';
import {
  closeSync,
  constants,
  fstatSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  renameSync,
  writeFileSync,
} from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { type BibEntry, hasValidProvenance, oneLine, parseBib } from '@overfull/core';
import { userCacheDir } from '../cache.js';
import { findConfigFile, loadConfig } from '../config.js';
import { canonicalEntry } from './entries.js';
import type { HookHarness } from './hook.js';

/** A .bib file larger than this is not read. */
const MAX_BIB_BYTES = 32 * 1024 * 1024;
/** Entries named in one message; the rest are counted. */
const MAX_LISTED = 10;

interface FileState {
  size: number;
  mtimeMs: number;
  /** sha256 of each entry's canonical text (whitespace and field order removed). */
  entries: string[];
}

export interface BibSnapshot {
  version: 1;
  files: Record<string, FileState>;
}

export interface NewEntry {
  file: string;
  key: string;
  line: number;
}

type Env = Record<string, string | undefined>;

/** Where the snapshot of the project in `root` is kept: the user cache, keyed by the root. */
export function snapshotPath(root: string, env: Env): string {
  const key = createHash('sha256').update(resolve(root)).digest('hex').slice(0, 16);
  return join(userCacheDir(env), key, 'guard-bib.json');
}

const hash = (e: BibEntry) => createHash('sha256').update(canonicalEntry(e)).digest('hex');

/** The .bib files to watch: those overfull.yml names or the main file loads, and any in the root. */
function bibFiles(root: string): string[] {
  const files = new Set<string>();
  try {
    for (const b of loadConfig(root).bib) files.add(b.replace(/\\/g, '/'));
  } catch {
    // An overfull.yml that cannot be read: the root's .bib files still count.
  }
  try {
    for (const e of readdirSync(root, { withFileTypes: true }))
      if (e.isFile() && /\.bib$/i.test(e.name)) files.add(e.name);
  } catch {
    // An unreadable root: nothing to watch.
  }
  return [...files].filter(
    (f) => !isAbsolute(f) && !relative(root, resolve(root, f)).startsWith('..'),
  );
}

/**
 * Size, time and text of a regular file, read through one descriptor; undefined when
 * absent. A symbolic link is not followed (`O_NOFOLLOW` makes the open itself fail, so
 * no check can go stale before the read; Windows has no such flag).
 */
function readBib(path: string): { size: number; mtimeMs: number; text?: string } | undefined {
  let fd: number;
  try {
    fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
  } catch {
    return undefined;
  }
  try {
    const st = fstatSync(fd);
    if (!st.isFile()) return undefined;
    return {
      size: st.size,
      mtimeMs: st.mtimeMs,
      ...(st.size <= MAX_BIB_BYTES ? { text: readFileSync(fd, 'utf8') } : {}),
    };
  } finally {
    closeSync(fd);
  }
}

/**
 * Compares the .bib files of `root` with `previous` and returns the new snapshot and the
 * entries that are new since it and carry no valid `overfull cite` marker. Without a
 * previous snapshot nothing is new: the first run only records the files.
 */
export function bibChanges(
  root: string,
  previous: BibSnapshot | undefined,
): { snapshot: BibSnapshot; added: NewEntry[] } {
  const snapshot: BibSnapshot = { version: 1, files: {} };
  const added: NewEntry[] = [];
  for (const file of bibFiles(root)) {
    const read = readBib(join(root, file));
    if (!read) continue;
    const before = previous?.files[file];
    if (before && before.size === read.size && before.mtimeMs === read.mtimeMs) {
      snapshot.files[file] = before;
      continue;
    }
    const entries = read.text === undefined ? [] : parseBib(read.text);
    snapshot.files[file] = { size: read.size, mtimeMs: read.mtimeMs, entries: entries.map(hash) };
    if (!previous) continue;
    const known = new Set(before?.entries ?? []);
    for (const e of entries) {
      if (known.has(hash(e)) || hasValidProvenance(e)) continue;
      added.push({ file, key: e.key, line: e.line });
    }
  }
  return { snapshot, added };
}

function readSnapshot(path: string): BibSnapshot | undefined {
  try {
    const data = JSON.parse(readFileSync(path, 'utf8')) as BibSnapshot;
    return data?.version === 1 && typeof data.files === 'object' ? data : undefined;
  } catch {
    return undefined;
  }
}

function writeSnapshot(path: string, snapshot: BibSnapshot): void {
  mkdirSync(dirname(path), { recursive: true });
  const tmp = `${path}.${process.pid}.tmp`;
  writeFileSync(tmp, JSON.stringify(snapshot));
  renameSync(tmp, path);
}

/**
 * A file name or citation key as the agent is shown it. The text comes from a file that
 * a download or a script may have written, so it must not read as an instruction: only
 * the characters keys and paths use are kept, each other one becomes `?`, and it is cut
 * to 80 characters.
 */
export function shownName(text: string): string {
  const safe = oneLine(text).replace(/[^\p{L}\p{N}_.:/+-]/gu, '?');
  return safe.length > 80 ? `${safe.slice(0, 79)}…` : safe;
}

/** What the agent is told about entries that appeared without `overfull cite`. */
export function addedMessage(added: NewEntry[]): string {
  const listed = added
    .slice(0, MAX_LISTED)
    .map((a) => `${shownName(a.file)}:${a.line} ${shownName(a.key)}`)
    .join(', ');
  const more = added.length > MAX_LISTED ? `, and ${added.length - MAX_LISTED} more` : '';
  return (
    `New .bib entries appeared that were not added by \`overfull cite\`: ${listed}${more}. ` +
    'A hand-written reference can be wrong or invented. If you wrote them (with a shell command, a script or a download), ' +
    'remove them and add each reference with `overfull cite <doi | arXiv:id | "title">`. ' +
    'If the author added them, leave them and tell the author they are not verified.'
  );
}

/**
 * The output that shows `message` to the agent after a tool call, per harness, without
 * hiding the tool's own result (read from the harnesses' hook documentation, 2026-12-04):
 *
 * Claude Code (PostToolUse): `{ decision: "block", reason }` adds the reason next to the
 * tool result; Claude still sees the result.
 * Gemini CLI (AfterTool): `hookSpecificOutput.additionalContext` is appended to the tool
 * result. (`decision: "deny"` would replace the result, so it is not used.)
 * Codex CLI (PostToolUse): `hookSpecificOutput.additionalContext` is added as developer
 * context. (`decision: "block"` would replace the tool result.)
 */
const AFTER_OUTPUT: Record<HookHarness, (message: string) => unknown> = {
  claude: (reason) => ({ decision: 'block', reason }),
  gemini: (additionalContext) => ({
    hookSpecificOutput: { hookEventName: 'AfterTool', additionalContext },
  }),
  codex: (additionalContext) => ({
    hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext },
  }),
};

/** The harness of an after-tool payload: Gemini names its event AfterTool, Codex sends a turn_id. */
export function afterHarness(payload: unknown): HookHarness {
  const p = (typeof payload === 'object' && payload !== null ? payload : {}) as Record<
    string,
    unknown
  >;
  if (p.hook_event_name === 'AfterTool') return 'gemini';
  if (typeof p.turn_id === 'string') return 'codex';
  return 'claude';
}

/**
 * Runs the after-tool hook in `cwd` (the payload's `cwd` when it names one): returns the
 * text to print, empty when there is nothing to tell. Never throws.
 */
export function runAfterHook(
  harness: HookHarness | undefined,
  payloadText: string,
  cwd: string,
  env: Env,
): string {
  try {
    let dir = cwd;
    let payload: unknown;
    try {
      payload = JSON.parse(payloadText);
      const named = (payload as { cwd?: unknown } | null)?.cwd;
      if (typeof named === 'string' && isAbsolute(named)) dir = named;
    } catch {
      // No usable payload: the hook's own folder is the project folder.
    }
    const config = findConfigFile(dir);
    if (!config) return '';
    const root = dirname(config);
    const path = snapshotPath(root, env);
    const { snapshot, added } = bibChanges(root, readSnapshot(path));
    writeSnapshot(path, snapshot);
    if (!added.length) return '';
    const output = AFTER_OUTPUT[harness ?? afterHarness(payload)](addedMessage(added));
    return `${JSON.stringify(output)}\n`;
  } catch {
    return '';
  }
}
