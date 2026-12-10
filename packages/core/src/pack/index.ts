/**
 * `overfull pack`: which files of a LaTeX project belong in an arXiv or camera-ready
 * source upload. Pure functions only (browser-safe): the CLI reads the files.
 */

/** Files LaTeX and its helpers write during a build; never part of an upload (the .bbl is added on purpose). */
const GENERATED =
  /\.(aux|bbl|bcf|blg|fdb_latexmk|fls|lof|lot|lol|log|out|toc|nav|snm|vrb|xmpi|run\.xml|synctex\.gz|xdv|glo|gls|glg|idx|ind|ilg|ist)$|-luamml-mathml\.html$/i;

export interface FlsInputs {
  /** Project-relative files the TeX run read, in first-read order, without duplicates. */
  files: string[];
  /** Absolute or `..` paths that point outside the project (other than the TeX distribution). */
  outside: string[];
}

/**
 * The project files a LaTeX run read, from its `.fls` recorder file. Paths inside the
 * working directory become relative; the TeX distribution (absolute paths elsewhere) is
 * ignored; build products (aux, log, pdf …) are dropped.
 */
export function parseFls(text: string): FlsInputs {
  const pwd = /^PWD (.+)$/m.exec(text)?.[1]?.trim().replace(/\\/g, '/');
  const seen = new Set<string>();
  const files: string[] = [];
  const outside: string[] = [];
  for (const m of text.matchAll(/^INPUT (.+)$/gm)) {
    let p = (m[1] as string).trim().replace(/\\/g, '/');
    if (/^\/|^[A-Za-z]:\//.test(p)) {
      if (!pwd || !p.startsWith(`${pwd}/`)) continue; // the TeX distribution
      p = p.slice(pwd.length + 1);
    }
    p = p.replace(/^(\.\/)+/, '');
    if (!p || GENERATED.test(p)) continue;
    if (p.startsWith('../')) {
      if (!outside.includes(p)) outside.push(p);
      continue;
    }
    if (seen.has(p)) continue;
    seen.add(p);
    files.push(p);
  }
  return { files, outside };
}

export interface PackCandidate {
  /** Project-relative path with `/` separators. */
  path: string;
  size: number;
}

export interface PackOptions {
  /** Main .tex file, relative to the project. */
  main: string;
  /** Files the build read (see `parseFls`). */
  read: string[];
  /** Files that exist in the project (the walk of the folder, `.git` and friends already pruned or not). */
  files: PackCandidate[];
  /** Name of the generated .bbl to add, when the build produced one. */
  bbl?: string;
  /** Largest single file to upload (default 10 MB). */
  maxFileBytes?: number;
}

export type ExcludeReason =
  | 'version-control'
  | 'build-product'
  | 'not-read'
  | 'too-large'
  | 'bibliography-in-bbl'
  | 'outside-project'
  | 'missing';

export interface PackPlan {
  /** Files for the archive, in sorted order; `bbl` appears under its arXiv name (`<main>.bbl`). */
  include: { path: string; size: number; from?: string }[];
  exclude: { path: string; reason: ExcludeReason; detail?: string }[];
}

/** arXiv's single-file limit is 50 MB; the whole upload is limited to 50 MB compressed. */
export const DEFAULT_MAX_FILE_BYTES = 10 * 1024 * 1024;

const VCS = /(^|\/)(\.git|\.hg|\.svn|\.overfull|node_modules|__MACOSX)(\/|$)|(^|\/)\.DS_Store$/;

/** Decide what goes into the archive and why every other file stays out. */
export function planPack(o: PackOptions): PackPlan {
  const limit = o.maxFileBytes ?? DEFAULT_MAX_FILE_BYTES;
  const read = new Set(o.read);
  read.add(o.main);
  const exist = new Map(o.files.map((f) => [f.path, f.size]));
  const include: PackPlan['include'] = [];
  const exclude: PackPlan['exclude'] = [];
  for (const f of [...o.files].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))) {
    if (VCS.test(f.path)) exclude.push({ path: f.path, reason: 'version-control' });
    else if (GENERATED.test(f.path)) exclude.push({ path: f.path, reason: 'build-product' });
    else if (!read.has(f.path)) exclude.push({ path: f.path, reason: 'not-read' });
    else if (o.bbl && /\.bib$/i.test(f.path))
      exclude.push({ path: f.path, reason: 'bibliography-in-bbl' });
    else if (f.size > limit)
      exclude.push({
        path: f.path,
        reason: 'too-large',
        detail: `${(f.size / 1048576).toFixed(1)} MB over the ${(limit / 1048576).toFixed(0)} MB limit`,
      });
    else include.push({ path: f.path, size: f.size });
  }
  for (const p of [...read].sort())
    if (!exist.has(p) && !GENERATED.test(p)) exclude.push({ path: p, reason: 'missing' });
  if (o.bbl) {
    const size = exist.get(o.bbl) ?? 0;
    const name = `${o.main.replace(/\.tex$/i, '')}.bbl`;
    include.push({ path: name, size, from: o.bbl });
    include.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  }
  return { include, exclude };
}

/**
 * Remove LaTeX comments, which are public in arXiv source. Whole-line comments are dropped;
 * trailing comments become a bare `%` so a line break is still ignored where it was. Escaped
 * `\%`, verbatim-like environments and the `\begin{comment}` environment are left as they are
 * except that `comment` blocks are removed.
 */
export function stripComments(src: string): string {
  const out: string[] = [];
  let verb: string | undefined;
  let block = false;
  for (const line of src.split('\n')) {
    if (block) {
      if (/^\s*\\end\{comment\}/.test(line)) block = false;
      continue;
    }
    if (verb) {
      out.push(line);
      if (line.includes(`\\end{${verb}}`)) verb = undefined;
      continue;
    }
    if (/^\s*\\begin\{comment\}/.test(line)) {
      block = true;
      continue;
    }
    if (/^%&/.test(line)) {
      out.push(line); // a format line: `%&latex`
      continue;
    }
    const v = /\\begin\{(verbatim\*?|lstlisting|minted|Verbatim)\}/.exec(line);
    if (v && !line.includes(`\\end{${v[1]}}`)) verb = v[1];
    if (v) {
      out.push(line);
      continue;
    }
    let cut = -1;
    for (let i = 0; i < line.length; i++) {
      const c = line[i];
      if (c === '\\') i++;
      else if (c === '%') {
        cut = i;
        break;
      }
    }
    if (cut < 0) out.push(line);
    else if (line.slice(0, cut).trim() === '') {
    } else out.push(`${line.slice(0, cut).replace(/\s+$/, '')}%`);
  }
  return out.join('\n');
}

export interface PackWarning {
  rule: 'pdfoutput-placement' | 'case-mismatch' | 'case-collision' | 'comment-author-name';
  path: string;
  message: string;
}

const MAX_COMMENT_WARNINGS = 10;
const escapeRe = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Comment text of a LaTeX file: after an unescaped `%`, and inside `\begin{comment}` blocks. */
function commentLines(src: string): { line: number; text: string }[] {
  const out: { line: number; text: string }[] = [];
  let block = false;
  let verb: string | undefined;
  src.split('\n').forEach((line, i) => {
    if (block) {
      if (/^\s*\\end\{comment\}/.test(line)) block = false;
      else out.push({ line: i + 1, text: line });
      return;
    }
    if (verb) {
      if (line.includes(`\\end{${verb}}`)) verb = undefined;
      return;
    }
    if (/^\s*\\begin\{comment\}/.test(line)) {
      block = true;
      return;
    }
    const v = /\\begin\{(verbatim\*?|lstlisting|minted|Verbatim)\}/.exec(line);
    if (v && !line.includes(`\\end{${v[1]}}`)) verb = v[1];
    for (let k = 0; k < line.length; k++) {
      if (line[k] === '\\') k++;
      else if (line[k] === '%') {
        out.push({ line: i + 1, text: line.slice(k + 1) });
        break;
      }
    }
  });
  return out;
}

/**
 * `comment-author-name`: an author's name in a comment of a file that goes into the archive.
 * arXiv and supplementary archives publish comments as written, and a double-blind reviewer who
 * opens the archive reads them. Each file is reported once per name; one-word names are ignored.
 */
function commentNameWarnings(
  names: string[],
  sources: { path: string; content: string }[],
): PackWarning[] {
  const needles = [
    ...new Set(names.map((n) => n.trim().split(/\s+/).join(' ')).filter((n) => n.includes(' '))),
  ].map((name) => ({
    name,
    re: new RegExp(
      `(?<![\\p{L}\\p{N}])${name.split(' ').map(escapeRe).join('\\s+')}(?![\\p{L}\\p{N}])`,
      'iu',
    ),
  }));
  const out: PackWarning[] = [];
  const ordered = [...sources].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  for (const f of ordered) {
    const comments = commentLines(f.content);
    for (const n of needles) {
      const hit = comments.find((c) => n.re.test(c.text));
      if (!hit) continue;
      out.push({
        rule: 'comment-author-name',
        path: f.path,
        message: `${f.path}:${hit.line} names "${n.name}" in a comment; the archive publishes comments. Remove it or pack with --strip-comments.`,
      });
      if (out.length >= MAX_COMMENT_WARNINGS) return out;
    }
  }
  return out;
}

export interface PackWarningInput {
  main: string;
  /** Text of the main .tex file. */
  mainText: string;
  /** Files the build read (see `parseFls`). */
  read: string[];
  /** Files that exist in the project. */
  files: PackCandidate[];
  /** Person names to look for in comments (from `\author` and git `user.name`). */
  names?: string[];
  /** Text of the source files that go into the archive, comments still in them. */
  sources?: { path: string; content: string }[];
}

/**
 * Upload problems a plan can show before arXiv does: `\pdfoutput=1` outside the first five lines of
 * the main file (arXiv ignores it there), a file the build read under a different letter case than
 * the one on disk (works on macOS and Windows, fails on arXiv's Linux), and two files whose names
 * differ only in case (one overwrites the other when unpacked on a case-insensitive disk).
 */
export function packWarnings(o: PackWarningInput): PackWarning[] {
  const out: PackWarning[] = [];
  const lines = o.mainText.split('\n');
  const at = lines.findIndex((l) => /^[^%]*\\pdfoutput\s*=\s*1/.test(l));
  if (at >= 5)
    out.push({
      rule: 'pdfoutput-placement',
      path: o.main,
      message: `\\pdfoutput=1 is on line ${at + 1}; arXiv only honours it in the first 5 lines. Move it above \\documentclass.`,
    });
  const exact = new Set(o.files.map((f) => f.path));
  const byLower = new Map<string, string[]>();
  for (const f of o.files) {
    const k = f.path.toLowerCase();
    byLower.set(k, [...(byLower.get(k) ?? []), f.path]);
  }
  for (const p of [...new Set(o.read)].sort()) {
    if (exact.has(p) || GENERATED.test(p)) continue;
    const hit = byLower.get(p.toLowerCase())?.[0];
    if (hit)
      out.push({
        path: p,
        rule: 'case-mismatch',
        message: `The build read ${p} but the file is ${hit}. Linux (arXiv) is case-sensitive: fix the spelling in the source.`,
      });
  }
  for (const names of [...byLower.values()].filter((n) => n.length > 1).sort())
    out.push({
      rule: 'case-collision',
      path: names.slice().sort()[0] as string,
      message: `${names.slice().sort().join(' and ')} differ only in letter case; they collide on case-insensitive disks.`,
    });
  if (o.names?.length && o.sources?.length) out.push(...commentNameWarnings(o.names, o.sources));
  return out;
}
