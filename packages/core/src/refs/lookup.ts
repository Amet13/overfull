/**
 * `lookup`: turn a DOI, an arXiv id or a title into a BibEntry built from real
 * metadata. Title queries only return a near-exact title match; a weak match
 * returns null, because an agent must never receive the wrong paper.
 */

import type { BibEntry } from '../bib/parse.js';
import { entryFromPublisherBibtex, entryFromRecord } from './entry.js';
import { HttpClient } from './http.js';
import { foldName, namesMatch, titleSimilarity } from './normalize.js';
import {
  aclByIdCached,
  arxivByIdCached,
  type Ctx,
  europepmcByIdCached,
  failureReason,
  resolveDoiCached,
  type SearchOutcome,
  titleSearch,
} from './search.js';
import { parseAclId } from './sources/acl.js';
import { parseArxivId } from './sources/arxiv.js';
import { fetchDoiBibtex, parseDoi } from './sources/doi.js';
import { parsePmcid, parsePmid } from './sources/europepmc.js';
import type {
  LookupCandidate,
  LookupHint,
  LookupResult,
  RefSource,
  RefsOptions,
  WorkRecord,
} from './types.js';

/** Minimum title similarity for a title query to return anything. */
export const LOOKUP_TITLE_THRESHOLD = 0.95;
/** Below this confidence, lookup returns null. */
export const LOOKUP_MIN_CONFIDENCE = 0.8;

const PUBLISHED_TYPES = new Set([
  'journal-article',
  'article-journal',
  'proceedings-article',
  'paper-conference',
  'book-chapter',
  'chapter',
  'book',
  'monograph',
  'edited-book',
  'dissertation',
  'article',
  'Journal Articles',
  'Conference and Workshop Papers',
  'Parts in Books or Collections',
  'Books and Theses',
]);

export type QueryKind = 'doi' | 'arxiv' | 'acl' | 'pmid' | 'pmcid' | 'title';

/**
 * Thrown when a title query matches several distinct works (for example two
 * papers both titled "Literate Programming"). Callers show the candidates and
 * ask for a DOI, or retry with an author/year hint. Never pick one silently.
 */
export class AmbiguousLookupError extends Error {
  readonly candidates: LookupCandidate[];
  constructor(query: string, candidates: LookupCandidate[]) {
    super(
      candidates.length > 1
        ? `"${query}" matches ${candidates.length} different works. Use a DOI or arXiv id, or narrow it with an author or year.`
        : `"${query}" is too short to identify one work. Use a DOI or arXiv id, or add an author or year.`,
    );
    this.name = 'AmbiguousLookupError';
    this.candidates = candidates;
  }
}

/** Short titles ("Literate programming") are shared by many works: require a hint. */
const MIN_UNHINTED_TITLE_WORDS = 3;
const STOPWORDS = new Set([
  'a',
  'an',
  'the',
  'of',
  'on',
  'in',
  'for',
  'and',
  'to',
  'with',
  'by',
  'at',
]);

function significantWords(title: string): number {
  return title
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((w) => w && !STOPWORDS.has(w)).length;
}

function matchesHint(r: WorkRecord, hint: LookupHint | undefined): boolean {
  if (!hint) return true;
  if (hint.author) {
    const surname = foldName(hint.author.trim().split(/\s+/).pop() ?? '');
    if (!r.authors.some((a) => namesMatch(foldName(a.family), surname))) return false;
  }
  if (hint.year !== undefined && !r.years.some((y) => Math.abs(y - (hint.year as number)) <= 1)) {
    return false;
  }
  return true;
}

function toCandidate(r: WorkRecord): LookupCandidate {
  return {
    title: r.title,
    authors: r.authors.map((a) => (a.given ? `${a.given} ${a.family}` : a.family)),
    ...(r.years.length ? { year: Math.min(...r.years) } : {}),
    ...(r.venue ? { venue: r.venue } : {}),
    ...(r.doi ? { doi: r.doi } : {}),
    ...(r.arxivId ? { arxivId: r.arxivId } : {}),
    source: r.source,
  };
}

/** Classifies a lookup query. */
export function queryKind(query: string): { kind: QueryKind; value: string } {
  const arxiv = parseArxivId(query);
  if (arxiv) return { kind: 'arxiv', value: arxiv };
  const doi = parseDoi(query);
  if (doi) return { kind: 'doi', value: doi };
  const acl = parseAclId(query);
  if (acl) return { kind: 'acl', value: acl };
  const pmid = parsePmid(query);
  if (pmid) return { kind: 'pmid', value: pmid };
  const pmcid = parsePmcid(query);
  if (pmcid) return { kind: 'pmcid', value: pmcid };
  return { kind: 'title', value: query.trim() };
}

/** Published versions outrank preprints, which outrank posted content and odds and ends. */
function typeRank(r: WorkRecord): number {
  if (r.source === 'arxiv' || r.type === 'Informal and Other Publications') return 2;
  if (PUBLISHED_TYPES.has(r.type ?? '')) return 3;
  if (r.type === 'posted-content' || r.type === 'preprint') return 1;
  return 0;
}

function sharesAuthor(a: WorkRecord, b: WorkRecord): boolean {
  return a.authors.some((x) =>
    b.authors.some((y) => namesMatch(foldName(x.family), foldName(y.family))),
  );
}

const firstYear = (r: WorkRecord) => (r.years.length ? Math.min(...r.years) : 9999);

interface Pick {
  record: WorkRecord;
  confidence: number;
}

/**
 * Among near-exact title matches, the earliest record anchors the work (copies
 * and spam re-deposits come later); within the anchor's author family the
 * published version wins. A strong match by different authors lowers confidence.
 */
export type TitlePick = Pick | { ambiguous: WorkRecord[] } | null;

/**
 * Among near-exact title matches (filtered by the hint), the earliest record
 * anchors the work (copies and spam re-deposits come later); within the
 * anchor's author family the published version wins. If another author family
 * also has a published or arXiv record with the same title, the query is
 * ambiguous and the caller must ask, never guess.
 */
export function pickTitleMatch(query: string, records: WorkRecord[], hint?: LookupHint): TitlePick {
  const strong = records
    .map((record) => ({ record, sim: titleSimilarity(query, record.title) }))
    .filter((c) => c.sim >= LOOKUP_TITLE_THRESHOLD && matchesHint(c.record, hint));
  if (!strong.length) return null;
  const anchor = [...strong].sort(
    (a, b) => firstYear(a.record) - firstYear(b.record) || typeRank(b.record) - typeRank(a.record),
  )[0] as (typeof strong)[number];
  const anchorYear = firstYear(anchor.record);
  const family = strong.filter((c) => c === anchor || sharesAuthor(c.record, anchor.record));
  const effectiveRank = (r: WorkRecord) =>
    firstYear(r) - anchorYear > 2 ? Math.min(typeRank(r), 1) : typeRank(r);
  const best = [...family].sort(
    (a, b) =>
      effectiveRank(b.record) - effectiveRank(a.record) ||
      (b.record.citations ?? 0) - (a.record.citations ?? 0) ||
      Number(!!b.record.doi) - Number(!!a.record.doi) ||
      firstYear(a.record) - firstYear(b.record),
  )[0] as (typeof strong)[number];
  const rivals = strong.filter((c) => !family.includes(c) && effectiveRank(c.record) >= 2);
  const unhintedShort =
    !hint?.author && hint?.year === undefined && significantWords(query) < MIN_UNHINTED_TITLE_WORDS;
  if (rivals.length || unhintedShort) {
    const seen: WorkRecord[] = [best.record];
    for (const c of [...rivals, ...strong]) {
      if (!seen.some((r) => r === c.record || sharesAuthor(r, c.record))) seen.push(c.record);
    }
    // A short title is too generic to trust even with a single match.
    if (seen.length > 1 || unhintedShort) return { ambiguous: seen.slice(0, 5) };
  }
  return { record: best.record, confidence: best.sim };
}

/** Records what answered, for `RefsOptions.onSearch`. */
function track(ctx: Ctx): SearchOutcome {
  ctx.outcome ??= { searched: [], failures: [] };
  return ctx.outcome;
}

async function tracked<T>(ctx: Ctx, source: RefSource, run: () => Promise<T>): Promise<T> {
  const o = track(ctx);
  try {
    const v = await run();
    if (!o.searched.includes(source)) o.searched.push(source);
    return v;
  } catch (err) {
    if (!ctx.opts.signal?.aborted) o.failures.push({ source, reason: failureReason(err) });
    throw err;
  }
}

async function lookupDoi(ctx: Ctx, doi: string): Promise<LookupResult | null> {
  const res = await tracked(ctx, 'doi.org', () => resolveDoiCached(ctx, doi));
  if (res.kind !== 'found') return null;
  const bibtex = await fetchDoiBibtex(ctx.client, doi);
  const entry = (bibtex && entryFromPublisherBibtex(bibtex, doi)) || entryFromRecord(res.record);
  return { entry, source: 'doi.org', confidence: 1 };
}

async function lookupArxiv(ctx: Ctx, id: string): Promise<LookupResult | null> {
  const record = await tracked(ctx, 'arxiv', () => arxivByIdCached(ctx, id));
  if (!record) return null;
  const published = (await publishedVersion(ctx, record)) ?? (await publishedByTitle(ctx, record));
  return published
    ? { ...published, source: 'arxiv', confidence: 1 }
    : { entry: entryFromRecord(record), source: 'arxiv', confidence: 1 };
}

/** Adds the arXiv id of the preprint to the entry of its published version. */
function keepEprint(entry: BibEntry, arxivId: string | undefined): BibEntry {
  if (arxivId && !entry.fields.eprint) {
    entry.fields.eprint = arxivId;
    entry.fields.archiveprefix ??= 'arXiv';
  }
  return entry;
}

/**
 * Whether `r` is the published version of the work `preprint` stands for: a journal or
 * proceedings record (not a preprint, not dblp's CoRR copy) with nearly the same title
 * and at least one author in common.
 */
function isPublishedVersionOf(r: WorkRecord, preprint: WorkRecord): boolean {
  return (
    typeRank(r) === 3 &&
    titleSimilarity(preprint.title, r.title) >= LOOKUP_TITLE_THRESHOLD &&
    sharesAuthor(r, preprint)
  );
}

/**
 * Among `records`, the published version of `preprint` closest to it in year (a conference
 * paper before its journal extension), one with a DOI first.
 */
function closestPublished(records: WorkRecord[], preprint: WorkRecord): WorkRecord | undefined {
  const year = firstYear(preprint);
  return records
    .filter((r) => isPublishedVersionOf(r, preprint))
    .sort(
      (a, b) =>
        Math.abs(firstYear(a) - year) - Math.abs(firstYear(b) - year) ||
        Number(!!b.doi) - Number(!!a.doi),
    )[0];
}

/**
 * The entry for a record: the publisher's BibTeX from doi.org when the record has a DOI and
 * that DOI names `title`, else an entry built from the record. `arxivId` is kept as
 * `eprint`.
 */
async function entryFor(
  ctx: Ctx,
  record: WorkRecord,
  title: string,
  arxivId: string | undefined,
  confidence: number,
): Promise<LookupResult> {
  if (record.doi && !record.doi.startsWith('10.48550/')) {
    const viaDoi = await lookupDoi(ctx, record.doi).catch(() => null);
    if (
      viaDoi &&
      titleSimilarity(title, viaDoi.entry.fields.title ?? '') >= LOOKUP_TITLE_THRESHOLD
    ) {
      return {
        ...viaDoi,
        entry: keepEprint(viaDoi.entry, arxivId),
        source: record.source,
        confidence,
      };
    }
  }
  return {
    entry: keepEprint(entryFromRecord(record), arxivId),
    source: record.source,
    confidence,
  };
}

/**
 * The published version of an arXiv preprint whose arXiv record names no DOI, as most
 * conference papers do (NeurIPS, ICLR, ICML): a title search with the first author (arXiv
 * itself not asked), stopping at the first index that has a published record by the same
 * authors. Null when no index has one, or when the search fails: the preprint is then
 * written as it is.
 */
async function publishedByTitle(ctx: Ctx, preprint: WorkRecord): Promise<LookupResult | null> {
  if (preprint.source !== 'arxiv' || !preprint.title) return null;
  ctx.deadline ??= Date.now() + (ctx.opts.titleBudgetMs ?? TITLE_LOOKUP_BUDGET_MS);
  let found: WorkRecord | undefined;
  const author = preprint.authors[0]?.family;
  const query = {
    title: preprint.title,
    isTex: false,
    skip: ['arxiv' as const],
    ...(author ? { firstAuthor: author } : {}),
  };
  await titleSearch(ctx, query, (records) => {
    found = closestPublished(records, preprint);
    return found !== undefined;
  }).catch(() => undefined);
  const published = found as WorkRecord | undefined;
  return published ? entryFor(ctx, published, preprint.title, preprint.arxivId, 1) : null;
}

/**
 * The published version of an arXiv preprint whose arXiv record names a DOI (and that
 * DOI's record has the same title): the publisher's entry, with the arXiv id kept as
 * `eprint`. Citing the version of record is what `reference-published-version` asks
 * for, so `cite` must not write the preprint in its place. Null when there is none.
 */
async function publishedVersion(ctx: Ctx, record: WorkRecord): Promise<LookupResult | null> {
  if (record.source !== 'arxiv' || !record.doi || record.doi.startsWith('10.48550/')) return null;
  const viaDoi = await lookupDoi(ctx, record.doi).catch(() => null);
  if (
    !viaDoi ||
    titleSimilarity(record.title, viaDoi.entry.fields.title ?? '') < LOOKUP_TITLE_THRESHOLD
  ) {
    return null;
  }
  if (record.arxivId) {
    viaDoi.entry.fields.eprint ??= record.arxivId;
    viaDoi.entry.fields.archiveprefix ??= 'arXiv';
  }
  return viaDoi;
}

/**
 * An entry for a record found by an identifier of its own index (ACL Anthology, Europe PMC):
 * the publisher's BibTeX from doi.org when the record has a DOI and that DOI names the same
 * title, else an entry built from the record.
 */
async function entryFromIdRecord(ctx: Ctx, record: WorkRecord): Promise<LookupResult> {
  if (record.doi && !record.doi.startsWith('10.48550/')) {
    const viaDoi = await lookupDoi(ctx, record.doi).catch(() => null);
    if (
      viaDoi &&
      titleSimilarity(record.title, viaDoi.entry.fields.title ?? '') >= LOOKUP_TITLE_THRESHOLD
    ) {
      return { ...viaDoi, source: record.source, confidence: 1 };
    }
  }
  return { entry: entryFromRecord(record), source: record.source, confidence: 1 };
}

async function lookupAcl(ctx: Ctx, id: string): Promise<LookupResult | null> {
  const record = await tracked(ctx, 'acl', () => aclByIdCached(ctx, id));
  return record ? entryFromIdRecord(ctx, record) : null;
}

async function lookupEuropePmc(
  ctx: Ctx,
  id: { pmid: string } | { pmcid: string },
): Promise<LookupResult | null> {
  const record = await tracked(ctx, 'europepmc', () => europepmcByIdCached(ctx, id));
  return record ? entryFromIdRecord(ctx, record) : null;
}

/** Total time a title lookup may spend across sources before it reports (ms). */
const TITLE_LOOKUP_BUDGET_MS = 10_000;

async function lookupTitle(
  ctx: Ctx,
  title: string,
  hint?: LookupHint,
): Promise<LookupResult | null> {
  ctx.deadline ??= Date.now() + (ctx.opts.titleBudgetMs ?? TITLE_LOOKUP_BUDGET_MS);
  const records: WorkRecord[] = [];
  const surname = hint?.author?.trim().split(/\s+/).pop();
  const query = {
    title,
    isTex: false,
    ...(surname ? { firstAuthor: surname, hinted: true } : {}),
    ...(hint?.year !== undefined ? { year: hint.year } : {}),
  };
  const outcome = await titleSearch(ctx, query, (found) => {
    records.push(...found);
    return false;
  });
  const o = track(ctx);
  for (const s of outcome.searched) if (!o.searched.includes(s)) o.searched.push(s);
  o.failures.push(...outcome.failures);
  const picked = pickTitleMatch(title, records, hint);
  if (picked && 'ambiguous' in picked) {
    throw new AmbiguousLookupError(title, picked.ambiguous.map(toCandidate));
  }
  const pick = picked;
  if (!pick || pick.confidence < LOOKUP_MIN_CONFIDENCE) {
    if (!outcome.searched.length && outcome.failures.length) {
      throw new Error(`lookup failed: ${outcome.failures.map((f) => f.reason).join('; ')}`);
    }
    return null;
  }
  const { record } = pick;
  const published = await publishedVersion(ctx, record);
  if (published) return { ...published, source: record.source, confidence: pick.confidence };
  // A preprint picked (the earliest record wins): its published version, when an index
  // has one, is the one to cite, as `cite arXiv:…` writes it.
  const version =
    record.arxivId && typeRank(record) < 3 ? closestPublished(records, record) : undefined;
  if (version) return entryFor(ctx, version, title, record.arxivId, pick.confidence);
  // A published record keeps the arXiv id of its preprint.
  const arxivId =
    record.arxivId ?? records.find((r) => r.arxivId && isPublishedVersionOf(record, r))?.arxivId;
  return entryFor(ctx, record, title, arxivId, pick.confidence);
}

/**
 * Looks up a DOI (bare or doi.org URL), an arXiv id (`arXiv:2401.12345`,
 * `2401.12345v2`), an ACL Anthology id (`2020.acl-main.1`, an aclanthology.org URL), a
 * PubMed id (`PMID:19872477`), a PubMed Central id (`PMC2323736`) or a title. Returns null when nothing confident is found;
 * throws `AmbiguousLookupError` when a title matches several works, and a plain
 * Error when no source could be reached at all.
 */
export async function lookup(query: string, opts: RefsOptions = {}): Promise<LookupResult | null> {
  if (opts.offline) return null;
  const ctx: Ctx = { client: new HttpClient(opts), opts };
  const { kind, value } = queryKind(query);
  try {
    if (kind === 'doi') return await lookupDoi(ctx, value);
    if (kind === 'arxiv') return await lookupArxiv(ctx, value);
    if (kind === 'acl') return await lookupAcl(ctx, value);
    if (kind === 'pmid') return await lookupEuropePmc(ctx, { pmid: value });
    if (kind === 'pmcid') return await lookupEuropePmc(ctx, { pmcid: value });
    return await lookupTitle(ctx, value, opts.hint);
  } finally {
    const o = track(ctx);
    // A source that failed once but answered later counts as answered.
    opts.onSearch?.({
      searched: o.searched,
      failures: o.failures.filter((f) => !o.searched.includes(f.source)),
    });
  }
}
