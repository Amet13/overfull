import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, relative, resolve } from 'node:path';
import {
  CHECK_IDS,
  type CheckId,
  type InlineProfile,
  resolveProfile,
  UnknownProfileError,
  type VenueProfile,
} from '@overfull/core';
import { parse as parseYaml } from 'yaml';
import { UsageError } from './io.js';
import { ambiguousMainError, detectMain } from './project.js';
import { safeImage, safeJobname, safeRelPath } from './safety.js';

export const DEFAULT_IMAGE = 'ghcr.io/amet13/overfull:4-slim';
const CONFIG_FILE = 'overfull.yml';

export type Engine = 'auto' | 'local' | 'docker';

export interface Config {
  /** Absolute project root (directory of overfull.yml, or cwd). */
  root: string;
  /** Absolute path of the config file, when one was loaded. */
  file?: string;
  main: string;
  /** Where `main` comes from, for messages and the report's `assumed` object. */
  mainSource: 'overfull.yml' | '--main' | 'main.tex' | 'detected' | 'default';
  /** Several possible main files and none chosen (`main` is then the default main.tex). Commands that need a main file call `requireMain`. */
  mainCandidates?: string[];
  jobname: string;
  bib: string[];
  /** True when `bib` was found in the main file (`\\bibliography`, `\\addbibresource`), not configured. */
  bibDiscovered: boolean;
  /** True when overfull.yml or .latexmkrc sets the jobname (otherwise it follows the main file). */
  jobnameFromConfig: boolean;
  /** Where the jobname comes from, for messages. */
  jobnameSource: 'overfull.yml' | '.latexmkrc' | 'main file';
  profile: VenueProfile;
  /** Inline venue overrides from overfull.yml (re-applied when `--profile` changes the base). */
  venue: InlineProfile;
  checks: CheckId[];
  references: {
    mailto?: string;
    ignore: string[];
    /** Where reference lookups are cached: the user cache dir (default) or `.overfull/cache`. */
    cache: 'user' | 'project';
    /** Require every entry to carry `x-overfull = {cite …}` provenance. */
    requireCite: boolean;
    /** Report bibliography entries that nothing cites (`reference-uncited`, info). Off by default. */
    reportUncited: boolean;
  };
  build: {
    engine: Engine;
    image: string;
    /** latexmk output directory, relative to root: build.outDir, else the .latexmkrc $out_dir, else '.'. */
    outDir: string;
    /** latexmk aux directory (the .latexmkrc $aux_dir, else outDir). */
    auxDir: string;
    /** True when outDir comes from overfull.yml, so `overfull build` passes -outdir/-auxdir. */
    outDirFromConfig: boolean;
  };
}

/** `$out_dir` / `$aux_dir` / `$jobname` set in the project's .latexmkrc (a simple assignment only). */
export function latexmkrcDirs(root: string): {
  outDir?: string;
  auxDir?: string;
  jobname?: string;
} {
  const out: { outDir?: string; auxDir?: string; jobname?: string } = {};
  for (const name of ['.latexmkrc', 'latexmkrc']) {
    const p = join(root, name);
    if (!existsSync(p)) continue;
    const text = readFileSync(p, 'utf8').replace(/(^|[^\\$])#.*$/gm, '$1');
    const o = /\$out_dir\s*=\s*['"]([^'"]+)['"]/.exec(text);
    const a = /\$aux_dir\s*=\s*['"]([^'"]+)['"]/.exec(text);
    // Only plain relative directories are used; anything else (variables, absolute paths) is ignored.
    const plain = (d: string | undefined) =>
      d !== undefined &&
      /^[A-Za-z0-9._/-]+$/.test(d) &&
      !d.startsWith('/') &&
      !d.startsWith('-') &&
      !d.split('/').includes('..');
    if (plain(o?.[1])) out.outDir = o?.[1] as string;
    if (plain(a?.[1])) out.auxDir = a?.[1] as string;
    const j = /\$jobname\s*=\s*['"]([^'"]+)['"]/.exec(text);
    if (j?.[1] && /^[A-Za-z0-9._-]+$/.test(j[1]) && !j[1].startsWith('-')) out.jobname = j[1];
    break;
  }
  return out;
}

const TOP_KEYS = ['main', 'jobname', 'bib', 'profile', 'checks', 'references', 'venue', 'build'];
const VENUE_KEYS = [
  'pageLimit',
  'paper',
  'anonymous',
  'disclosure',
  'accessibility',
  'arxiv',
  'reviewRecords',
  'leftoversAllow',
  'leftovers',
  'figures',
  'checks',
  'name',
  'description',
  'extends',
];
const LEVELS = ['required', 'recommended', 'off'];

class ConfigError extends UsageError {
  constructor(file: string, message: string) {
    super(`${basename(file)}: ${message}`);
  }
}

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v);

function stringList(v: unknown, field: string, file: string): string[] {
  if (typeof v === 'string') return [v];
  if (Array.isArray(v) && v.every((x) => typeof x === 'string')) return v as string[];
  throw new ConfigError(file, `\`${field}\` must be a string or a list of strings`);
}

/** Levenshtein distance between two strings. */
export function editDistance(a: string, b: string): number {
  const d = Array.from(
    { length: a.length + 1 },
    (_, i) => [i, ...Array(b.length).fill(0)] as number[],
  );
  for (let j = 1; j <= b.length; j++) (d[0] as number[])[j] = j;
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      const row = d[i] as number[];
      const prev = d[i - 1] as number[];
      row[j] = Math.min(
        (prev[j] as number) + 1,
        (row[j - 1] as number) + 1,
        (prev[j - 1] as number) + (a[i - 1] === b[j - 1] ? 0 : 1),
      );
    }
  }
  return (d[a.length] as number[])[b.length] as number;
}

function closest(word: string, options: string[]): string | undefined {
  const best = options
    .map((o) => ({ o, d: editDistance(word.toLowerCase(), o.toLowerCase()) }))
    .sort((x, y) => x.d - y.d)[0];
  return best && best.d <= Math.max(2, Math.floor(word.length / 3)) ? best.o : undefined;
}

function checkKeys(obj: Obj, allowed: string[], where: string, file: string): void {
  for (const k of Object.keys(obj)) {
    if (allowed.includes(k)) continue;
    const hint = closest(k, allowed);
    throw new ConfigError(
      file,
      `unknown key \`${where}${k}\`${hint ? ` (did you mean \`${where}${hint}\`?)` : ''}`,
    );
  }
}

function validateVenue(v: unknown, file: string): InlineProfile {
  if (!isObj(v)) throw new ConfigError(file, '`venue` must be a mapping');
  checkKeys(v, VENUE_KEYS, 'venue.', file);
  const out: InlineProfile = {};
  if (v.pageLimit !== undefined) {
    const pl = v.pageLimit;
    if (typeof pl === 'number') out.pageLimit = { max: pl };
    else if (isObj(pl) && typeof pl.max === 'number' && pl.max > 0) {
      out.pageLimit = { max: pl.max };
      if (pl.endLabel !== undefined) {
        if (typeof pl.endLabel !== 'string')
          throw new ConfigError(file, '`venue.pageLimit.endLabel` must be a string');
        out.pageLimit.endLabel = pl.endLabel;
      }
    } else
      throw new ConfigError(
        file,
        '`venue.pageLimit` must be a number or `{ max: 9, endLabel: overfull:main-end }`',
      );
  }
  if (v.paper !== undefined) {
    if (!['a4', 'letter', 'any'].includes(String(v.paper)))
      throw new ConfigError(file, '`venue.paper` must be a4, letter or any');
    out.paper = v.paper as 'a4' | 'letter' | 'any';
  }
  for (const k of ['anonymous', 'arxiv'] as const) {
    if (v[k] === undefined) continue;
    if (typeof v[k] !== 'boolean')
      throw new ConfigError(file, `\`venue.${k}\` must be true or false`);
    out[k] = v[k] as boolean;
  }
  for (const k of ['disclosure', 'accessibility'] as const) {
    if (v[k] === undefined) continue;
    if (!LEVELS.includes(String(v[k])))
      throw new ConfigError(file, `\`venue.${k}\` must be required, recommended or off`);
    out[k] = v[k] as 'required' | 'recommended' | 'off';
  }
  if (v.reviewRecords !== undefined) {
    if (!['ignore', 'check'].includes(String(v.reviewRecords)))
      throw new ConfigError(file, '`venue.reviewRecords` must be ignore or check');
    out.reviewRecords = v.reviewRecords as 'ignore' | 'check';
  }
  if (v.leftovers !== undefined) {
    if (!['warn', 'error', 'off'].includes(String(v.leftovers)))
      throw new ConfigError(file, '`venue.leftovers` must be warn, error or off');
    out.leftovers = v.leftovers as 'warn' | 'error' | 'off';
  }
  if (v.figures !== undefined) {
    const f = v.figures as Record<string, unknown> | null;
    const num = (x: unknown, max: number) =>
      typeof x === 'number' && Number.isFinite(x) && x > 0 && x <= max;
    if (typeof f !== 'object' || f === null || Array.isArray(f))
      throw new ConfigError(file, '`venue.figures` must be a mapping: minDpi, minTextPt, severity');
    const o: NonNullable<typeof out.figures> = {};
    for (const [k, x] of Object.entries(f)) {
      if (k === 'minDpi' && num(x, 2400)) o.minDpi = x as number;
      else if (k === 'minTextPt' && num(x, 100)) o.minTextPt = x as number;
      else if (k === 'severity' && ['warn', 'error', 'off'].includes(String(x)))
        o.severity = x as 'warn' | 'error' | 'off';
      else
        throw new ConfigError(
          file,
          `\`venue.figures.${k}\` is not valid: minDpi (1-2400), minTextPt (1-100) or severity (warn, error, off)`,
        );
    }
    out.figures = o;
  }
  if (v.leftoversAllow !== undefined) {
    const a = v.leftoversAllow;
    if (
      !Array.isArray(a) ||
      a.length > 100 ||
      !a.every((x) => typeof x === 'string' && /^\\?[A-Za-z@]{1,60}$/.test(x))
    )
      throw new ConfigError(
        file,
        '`venue.leftoversAllow` must be a list of macros (`\\todo`) and words (`XXX`)',
      );
    out.leftoversAllow = a as string[];
  }
  for (const k of ['name', 'description', 'extends'] as const) {
    if (v[k] !== undefined) out[k] = String(v[k]);
  }
  if (v.checks !== undefined) out.checks = parseChecks(v.checks, file, 'venue.checks');
  return out;
}

export function parseChecks(v: unknown, file: string, field = 'checks'): CheckId[] {
  const list = stringList(v, field, file);
  for (const c of list) {
    if (!(CHECK_IDS as readonly string[]).includes(c)) {
      throw new ConfigError(
        file,
        `unknown check "${c}" in \`${field}\`; use ${CHECK_IDS.join(', ')}`,
      );
    }
  }
  return list as CheckId[];
}

/** Bibliography files named in the main file, or every *.bib in the root. */
function discoverBib(root: string, main: string): string[] {
  const mainPath = join(root, main);
  if (existsSync(mainPath)) {
    const src = readFileSync(mainPath, 'utf8').replace(/(^|[^\\])%.*$/gm, '$1');
    const found: string[] = [];
    for (const m of src.matchAll(/\\addbibresource(?:\[[^\]]*\])?\{([^}]+)\}/g))
      found.push((m[1] as string).trim());
    for (const m of src.matchAll(/\\bibliography\{([^}]+)\}/g)) {
      for (const b of (m[1] as string).split(',')) {
        const name = b.trim();
        if (name) found.push(name.endsWith('.bib') ? name : `${name}.bib`);
      }
    }
    const rel = dirname(main);
    const resolved = found.map((f) => (rel === '.' || isAbsolute(f) ? f : join(rel, f)));
    if (resolved.length) return [...new Set(resolved)];
  }
  try {
    return readdirSync(root)
      .filter((f) => f.endsWith('.bib'))
      .sort();
  } catch {
    return [];
  }
}

/**
 * The overfull.yml (or overfull.yaml) in `dir` or the nearest folder above it. The
 * search stops at the git root (a folder with `.git`) or the filesystem root.
 */
export function findConfigFile(dir: string): string | undefined {
  let d = resolve(dir);
  for (;;) {
    for (const name of [CONFIG_FILE, 'overfull.yaml']) {
      if (existsSync(join(d, name))) return join(d, name);
    }
    if (existsSync(join(d, '.git'))) return undefined;
    const parent = dirname(d);
    if (parent === d) return undefined;
    d = parent;
  }
}

/** Where a command works: the project folder and how to read paths typed in `cwd`. */
export interface ProjectLocation {
  /** The folder of overfull.yml when it is in `cwd` or a folder above; else `cwd`. */
  root: string;
  /** The config file when it was found above `cwd`, relative to `cwd` (`../overfull.yml`). */
  above?: string;
  /** A path typed relative to `cwd`, made relative to `root`. Absolute paths stay as they are. */
  rebase: (path: string) => string;
}

/**
 * Finds the project for a command run in `cwd`: overfull.yml in `cwd` or the nearest
 * folder above (up to the git root). With an explicit `--config`, `cwd` stays the root.
 */
export function locateProject(cwd: string, explicit?: string): ProjectLocation {
  const same: ProjectLocation = { root: cwd, rebase: (p) => p };
  if (explicit) return same;
  const file = findConfigFile(cwd);
  if (!file || resolve(dirname(file)) === resolve(cwd)) return same;
  const root = dirname(file);
  return {
    root,
    above: relative(cwd, file).split('\\').join('/'),
    rebase: (p) =>
      isAbsolute(p) ? p : relative(root, resolve(cwd, p)).split('\\').join('/') || '.',
  };
}

/** The config file: `explicit` (which must exist), else overfull.yml or overfull.yaml in `cwd`. */
function configFileIn(cwd: string, explicit?: string): string | undefined {
  if (explicit) {
    const file = resolve(cwd, explicit);
    if (!existsSync(file)) throw new UsageError(`Config file not found: ${explicit}`);
    return file;
  }
  for (const name of [CONFIG_FILE, 'overfull.yaml']) {
    if (existsSync(join(cwd, name))) return join(cwd, name);
  }
  return undefined;
}

/** The top-level mapping of `file`, with only known keys; `{}` without a file. */
function readRaw(file: string | undefined): Obj {
  if (!file) return {};
  let data: unknown;
  try {
    data = parseYaml(readFileSync(file, 'utf8'));
  } catch (err) {
    throw new ConfigError(
      file,
      // The whole message: its first line ends with "at line 2, column 5:" and the
      // lines after it show where.
      `invalid YAML: ${err instanceof Error ? err.message.trimEnd() : String(err)}`,
    );
  }
  if (data !== null && data !== undefined && !isObj(data))
    throw new ConfigError(file, 'must be a mapping of keys to values');
  const raw = (data as Obj | null) ?? {};
  checkKeys(raw, TOP_KEYS, '', file);
  return raw;
}

type MainChoice = Pick<Config, 'main' | 'mainSource' | 'mainCandidates'>;

/** The main file: `--main`, then `main` in overfull.yml, then detection, then main.tex. */
function chooseMain(
  root: string,
  raw: Obj,
  rc: ReturnType<typeof latexmkrcDirs>,
  flag?: string,
): MainChoice {
  if (flag !== undefined) {
    const main = safeRelPath(flag);
    if (!existsSync(join(root, main))) throw new UsageError(`Main file not found: ${flag}`);
    return { main, mainSource: '--main' };
  }
  if (raw.main !== undefined)
    return { main: safeRelPath(raw.main as string), mainSource: 'overfull.yml' };
  const found = detectMain(root, [
    ...new Set(['.', rc.outDir ?? '.', rc.auxDir ?? rc.outDir ?? '.']),
  ]);
  if (found.main)
    return { main: found.main, mainSource: found.how === 'main.tex' ? 'main.tex' : 'detected' };
  return {
    main: 'main.tex',
    mainSource: 'default',
    ...(found.candidates.length > 1 ? { mainCandidates: found.candidates } : {}),
  };
}

/** `profile` (a name or an inline mapping) and `venue` overrides, resolved to one profile. */
function chooseProfile(raw: Obj, f: string): { profile: VenueProfile; venue: InlineProfile } {
  let inline: InlineProfile = {};
  let profileName = 'generic';
  if (typeof raw.profile === 'string') profileName = raw.profile;
  else if (isObj(raw.profile)) inline = validateVenue(raw.profile, f);
  else if (raw.profile !== undefined) throw new ConfigError(f, '`profile` must be a profile name');
  if (raw.venue !== undefined) inline = { ...inline, ...validateVenue(raw.venue, f) };
  try {
    return {
      profile: resolveProfile({ extends: inline.extends ?? profileName, ...inline }),
      venue: inline,
    };
  } catch (err) {
    if (err instanceof UnknownProfileError) throw new ConfigError(f, err.message);
    throw err;
  }
}

/** An optional boolean key of `obj`: false when absent. */
function flag(obj: Obj, key: string, where: string, f: string): boolean {
  if (obj[key] !== undefined && typeof obj[key] !== 'boolean')
    throw new ConfigError(f, `\`${where}${key}\` must be true or false`);
  return obj[key] === true;
}

function readReferences(
  raw: Obj,
  f: string,
  env: Record<string, string | undefined>,
): Config['references'] {
  const refs = raw.references ?? {};
  if (!isObj(refs)) throw new ConfigError(f, '`references` must be a mapping');
  checkKeys(refs, ['mailto', 'ignore', 'cache', 'requireCite', 'reportUncited'], 'references.', f);
  const cache = refs.cache ?? 'user';
  if (cache !== 'user' && cache !== 'project')
    throw new ConfigError(f, '`references.cache` must be user or project');
  const requireCite = flag(refs, 'requireCite', 'references.', f);
  const reportUncited = flag(refs, 'reportUncited', 'references.', f);
  const mailto = (typeof refs.mailto === 'string' ? refs.mailto : undefined) ?? env.OVERFULL_MAILTO;
  const ignore = refs.ignore !== undefined ? stringList(refs.ignore, 'references.ignore', f) : [];
  return { ...(mailto ? { mailto } : {}), ignore, cache, requireCite, reportUncited };
}

const normDir = (d: string) =>
  d === '.' || d === './' ? '.' : d.replace(/^\.\//, '').replace(/\/+$/, '');

function readBuild(
  raw: Obj,
  f: string,
  env: Record<string, string | undefined>,
  rc: ReturnType<typeof latexmkrcDirs>,
): Config['build'] {
  const build = raw.build ?? {};
  if (!isObj(build)) throw new ConfigError(f, '`build` must be a mapping');
  checkKeys(build, ['engine', 'image', 'outDir'], 'build.', f);
  const engine = (build.engine ?? 'auto') as Engine;
  if (!['auto', 'local', 'docker'].includes(engine))
    throw new ConfigError(f, '`build.engine` must be auto, local or docker');
  if (build.image !== undefined && typeof build.image !== 'string')
    throw new ConfigError(f, '`build.image` must be a Docker image name');
  const image = env.OVERFULL_IMAGE
    ? safeImage(env.OVERFULL_IMAGE, 'OVERFULL_IMAGE')
    : build.image
      ? safeImage(build.image as string, 'build.image in overfull.yml')
      : DEFAULT_IMAGE;
  if (build.outDir !== undefined && typeof build.outDir !== 'string')
    throw new ConfigError(f, '`build.outDir` must be a directory name');
  const outDir = normDir(
    safeRelPath((build.outDir as string | undefined) ?? rc.outDir ?? '.', 'output directory'),
  );
  const auxDir =
    build.outDir !== undefined
      ? outDir
      : normDir(safeRelPath(rc.auxDir ?? outDir, 'aux directory'));
  return { engine, image, outDir, auxDir, outDirFromConfig: build.outDir !== undefined };
}

/** Finds overfull.yml in `cwd` (or uses `explicit`) and returns the validated config with defaults. */
export function loadConfig(
  cwd: string,
  explicit?: string,
  env: Record<string, string | undefined> = {},
  opts: { main?: string } = {},
): Config {
  const file = configFileIn(cwd, explicit);
  const root = file ? dirname(file) : cwd;
  const raw = readRaw(file);
  const f = file ?? join(root, CONFIG_FILE);
  if (raw.main !== undefined && typeof raw.main !== 'string')
    throw new ConfigError(f, '`main` must be a file name');
  if (raw.jobname !== undefined && typeof raw.jobname !== 'string')
    throw new ConfigError(f, '`jobname` must be a string');
  const rc = latexmkrcDirs(root);
  const { main, mainSource, mainCandidates } = chooseMain(root, raw, rc, opts.main);
  const jobnameSource: Config['jobnameSource'] =
    raw.jobname !== undefined ? 'overfull.yml' : rc.jobname ? '.latexmkrc' : 'main file';
  const jobname = safeJobname(
    (raw.jobname as string | undefined) ?? rc.jobname ?? basename(main).replace(/\.tex$/i, ''),
  );
  const bib = raw.bib !== undefined ? stringList(raw.bib, 'bib', f) : discoverBib(root, main);
  const { profile, venue } = chooseProfile(raw, f);
  const checks =
    raw.checks !== undefined ? parseChecks(raw.checks, f) : (profile.checks ?? [...CHECK_IDS]);

  const config: Config = {
    root,
    main,
    mainSource,
    ...(mainCandidates ? { mainCandidates } : {}),
    jobname,
    bib,
    bibDiscovered: raw.bib === undefined,
    jobnameFromConfig: jobnameSource !== 'main file',
    jobnameSource,
    profile,
    venue,
    checks,
    references: readReferences(raw, f, env),
    build: readBuild(raw, f, env, rc),
  };
  if (file) config.file = file;
  return config;
}

/** Throws a usage error when several .tex files could be the main file and none was chosen. */
export function requireMain(config: Config): void {
  if (config.mainCandidates) throw ambiguousMainError(config.mainCandidates);
}

export { closest };
