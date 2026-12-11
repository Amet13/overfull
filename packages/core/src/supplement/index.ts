/**
 * `overfull check --supplement <dir|zip>`: rules for the supplementary archive a venue lets
 * authors upload with the paper. Pure functions only (browser-safe): the CLI walks the folder
 * or reads the zip and passes the entries in.
 */
import type { Problem, RuleInfo } from '../types.js';
import { HOME_PATH } from '../venue/anonymity-paths.js';

export interface SupplementEntry {
  /** Path inside the archive or folder, with `/` separators. */
  path: string;
  /** Uncompressed size in bytes. */
  size: number;
  /** The text of a small text file; absent for binaries and large files. */
  text?: string;
}

export interface SupplementOptions {
  /** Largest allowed total size in bytes (from the venue's call; never guessed). */
  maxBytes?: number;
  /** Author names to look for in file names and text files. */
  authors?: string[];
}

const FORBIDDEN_DIRS = [
  '.git',
  '.hg',
  '.svn',
  '__MACOSX',
  '__pycache__',
  '.ipynb_checkpoints',
  '.idea',
  '.vscode',
  'node_modules',
  '.venv',
];
const FORBIDDEN_FILE = /(?:^|\/)(?:\.DS_Store|Thumbs\.db|\.env)$|\.(?:pyc|pyo|swp)$/;
const README = /(?:^|\/)readme(?:\.[a-z]+)?$/i;
const LOCAL_CHAR = /[A-Za-z0-9._%+-]/;
const DOMAIN_CHAR = /[A-Za-z0-9.-]/;
const MAX_SCAN_LINE = 4000;
const HARMLESS_EMAIL = /@(?:example\.(?:com|org|net)|users\.noreply\.github\.com)$|^noreply@/i;

export const supplementRules: RuleInfo[] = [
  {
    id: 'supplement-too-large',
    check: 'venue',
    severity: 'error',
    title: 'Supplementary archive over the size limit',
    summary:
      'The supplementary files add up to more than the limit given with `--supplement-max-mb`. Take the limit from the venue call.',
    fix: 'Remove checkpoints, data sets and build output, or host large files elsewhere and link them anonymously.',
  },
  {
    id: 'supplement-forbidden-entry',
    check: 'venue',
    severity: 'warning',
    title: 'Version control, cache or system file in the supplement',
    summary:
      'The supplement holds a `.git` folder, a cache (`__pycache__`, `.ipynb_checkpoints`), an editor folder or a system file (`.DS_Store`, `.env`). They leak history and author names and add size.',
    fix: 'Build the archive from a clean export (`git archive`), or delete these entries before zipping.',
  },
  {
    id: 'supplement-no-readme',
    check: 'venue',
    severity: 'info',
    title: 'Supplement without a README',
    summary:
      'No `README` file at the top of the supplement. Reviewers open the code with only that file as a guide.',
    fix: 'Add a short README: what is in the archive and how to run it.',
  },
  {
    id: 'supplement-anonymity',
    check: 'venue',
    severity: 'error',
    title: 'Author name, email or home path in the supplement',
    summary:
      'A file name or text file holds an author name, an email address or a home-directory path (`/home/<user>/`). Reviewers see it, and a double-blind venue can desk-reject for it.',
    fix: 'Replace it with `Anonymous` or a relative path, and rebuild the archive.',
  },
  {
    id: 'supplement-unreadable',
    check: 'venue',
    severity: 'error',
    title: 'Supplement cannot be opened',
    summary:
      'The supplement path is missing, is not a folder or a zip file, or the zip is damaged.',
    fix: 'Check the path and re-create the zip.',
  },
];

/** Email addresses in a line, found around each `@` in linear time (no backtracking regex). */
function emailsIn(text: string): string[] {
  const out: string[] = [];
  if (text.length > MAX_SCAN_LINE) return out;
  for (let at = text.indexOf('@'); at >= 0; at = text.indexOf('@', at + 1)) {
    let start = at;
    while (start > 0 && LOCAL_CHAR.test(text[start - 1] as string)) start--;
    let end = at + 1;
    while (end < text.length && DOMAIN_CHAR.test(text[end] as string)) end++;
    const domain = text.slice(at + 1, end).replace(/\.+$/, '');
    if (start < at && /^[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}$/.test(domain))
      out.push(`${text.slice(start, at)}@${domain}`);
  }
  return out;
}

function escapeRe(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function forbiddenDir(path: string): string | undefined {
  const parts = path.split('/');
  return parts.slice(0, -1).find((p) => FORBIDDEN_DIRS.includes(p));
}

function forbiddenProblems(entries: SupplementEntry[]): Problem[] {
  const out: Problem[] = [];
  const seenDirs = new Set<string>();
  for (const e of entries) {
    const dir = forbiddenDir(e.path);
    let what: string | undefined;
    let file = e.path;
    if (dir) {
      const parts = e.path.split('/');
      file = `${parts.slice(0, parts.indexOf(dir) + 1).join('/')}/`;
      if (seenDirs.has(file)) continue;
      seenDirs.add(file);
      what = `The \`${dir}\` folder`;
    } else if (FORBIDDEN_FILE.test(e.path)) {
      what = `\`${e.path}\``;
    }
    if (!what) continue;
    out.push({
      rule: 'supplement-forbidden-entry',
      check: 'venue',
      severity: 'warning',
      message: `${what} is in the supplement`,
      location: { file },
      detail:
        'Version control history, caches and system files carry author names, paths and size nobody needs.',
      fix: 'Build the archive from a clean export (`git archive`), or delete it before zipping.',
      data: { path: file },
    });
  }
  return out;
}

function anonymityProblems(entries: SupplementEntry[], authors: string[]): Problem[] {
  const names = authors.map((a) => a.trim()).filter((a) => a.length >= 3);
  const nameRe = names.length
    ? new RegExp(`(?<![\\p{L}\\p{N}])(?:${names.map(escapeRe).join('|')})(?![\\p{L}\\p{N}])`, 'iu')
    : undefined;
  const out: Problem[] = [];
  const add = (path: string, line: number | undefined, what: string, found: string) => {
    out.push({
      rule: 'supplement-anonymity',
      check: 'venue',
      severity: 'error',
      message: `${what} in the supplement: ${found}`,
      location: { file: path, ...(line ? { line } : {}) },
      detail:
        'Reviewers open the supplement, so anything that names the authors breaks a double-blind review.',
      fix: 'Replace it with `Anonymous` or a relative path, and rebuild the archive.',
      data: { path, what },
    });
  };
  for (const e of entries) {
    if (forbiddenDir(e.path)) continue;
    const m = nameRe?.exec(e.path);
    if (m) add(e.path, undefined, 'Author name in a file name', m[0]);
    if (e.text === undefined) continue;
    const lines = e.text.split(/\r?\n/);
    let reported = 0;
    for (let i = 0; i < lines.length && reported < 5; i++) {
      const text = lines[i] as string;
      const home = HOME_PATH.exec(text);
      const name = nameRe?.exec(text);
      const email = emailsIn(text).find((x) => !HARMLESS_EMAIL.test(x));
      const hit = name
        ? ['Author name', name[0]]
        : email
          ? ['Email address', email]
          : home
            ? ['Home-directory path', home[0]]
            : undefined;
      if (!hit) continue;
      add(e.path, i + 1, hit[0] as string, hit[1] as string);
      reported++;
    }
  }
  return out;
}

/** All supplement findings for a list of entries. */
export function supplementProblems(
  entries: SupplementEntry[],
  opts: SupplementOptions = {},
): Problem[] {
  const problems: Problem[] = [];
  const total = entries.reduce((n, e) => n + e.size, 0);
  if (opts.maxBytes !== undefined && total > opts.maxBytes) {
    const mb = (n: number) => (n / 1_000_000).toFixed(1);
    problems.push({
      rule: 'supplement-too-large',
      check: 'venue',
      severity: 'error',
      message: `The supplement is ${mb(total)} MB, over the ${mb(opts.maxBytes)} MB limit`,
      detail: 'Counted as the uncompressed size of all files.',
      fix: 'Remove checkpoints, data sets and build output, or host large files elsewhere and link them anonymously.',
      data: { bytes: total, limit: opts.maxBytes },
    });
  }
  problems.push(...forbiddenProblems(entries));
  if (
    entries.length &&
    !entries.some((e) => README.test(e.path) && e.path.split('/').length <= 2)
  ) {
    problems.push({
      rule: 'supplement-no-readme',
      check: 'venue',
      severity: 'info',
      message: 'The supplement has no README at its top',
      fix: 'Add a short README: what is in the archive and how to run it.',
    });
  }
  problems.push(...anonymityProblems(entries, opts.authors ?? []));
  return problems;
}
