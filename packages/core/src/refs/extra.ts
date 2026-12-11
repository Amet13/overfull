/**
 * Problems that are not lookup outcomes: a retracted work (`reference-retracted`), an arXiv
 * entry with a published version (`reference-published-version`), two entries for one work
 * (`reference-duplicate`, offline) and entries nothing cites (`reference-uncited`, off by
 * default). Each is built from the results and entries `refsCheck` already has.
 */

import type { BibEntry } from '../bib/parse.js';
import type { Location, Problem } from '../types.js';
import { identifiersOf } from './kind.js';
import { bibYear } from './match.js';
import { normalizeTitle } from './normalize.js';
import type { RefResult } from './types.js';

function locationOf(r: RefResult | undefined, entry: BibEntry | undefined): Location | undefined {
  return (
    r?.location ??
    (entry?.line ? { line: entry.line, ...(entry.file ? { file: entry.file } : {}) } : undefined)
  );
}

const ASSERTED_BY: Record<string, string> = {
  'retraction-watch': 'Retraction Watch',
  publisher: 'the publisher',
};

/** `reference-retracted`: CrossRef records the matched work as retracted or withdrawn. */
export function retractedProblems(results: RefResult[], byKey: Map<string, BibEntry>): Problem[] {
  const problems: Problem[] = [];
  for (const r of results) {
    const n = r.retraction;
    if (!n) continue;
    const entry = byKey.get(r.key);
    const location = locationOf(r, entry);
    const word = n.kind === 'withdrawal' ? 'withdrawn' : 'retracted';
    const who = n.assertedBy ? (ASSERTED_BY[n.assertedBy] ?? n.assertedBy) : undefined;
    const notice = n.noticeDoi ? `https://doi.org/${n.noticeDoi}` : undefined;
    problems.push({
      rule: 'reference-retracted',
      check: 'references',
      severity: 'error',
      message: `\`${r.key}\` is recorded as ${word} (DOI ${n.doi})`,
      ...(location ? { location } : {}),
      detail: [
        `CrossRef lists a ${n.kind} for ${n.doi}${n.date ? `, dated ${n.date}` : ''}${who ? `, asserted by ${who}` : ''}.`,
        notice ? `Notice: ${notice}` : undefined,
      ]
        .filter(Boolean)
        .join(' '),
      fix: `Read the notice${notice ? ` (${notice})` : ''}. Do not cite the work as sound evidence: replace it with a work that stands, or cite it only to say it was ${word}, together with the notice.`,
      ...(entry?.raw ? { evidence: entry.raw } : {}),
      data: {
        key: r.key,
        doi: n.doi,
        kind: n.kind,
        ...(n.noticeDoi ? { noticeDoi: n.noticeDoi } : {}),
        ...(n.date ? { date: n.date } : {}),
        ...(n.assertedBy ? { assertedBy: n.assertedBy } : {}),
      },
    });
  }
  return problems;
}

/**
 * `reference-retraction-unchecked`: one note for the run when CrossRef could not be asked
 * about some works. Silence would read as "none of them is retracted".
 */
export function retractionUncheckedProblems(results: RefResult[]): Problem[] {
  const missed = results.filter((r) => r.retractionUnchecked);
  if (!missed.length) return [];
  const reason = missed[missed.length - 1]?.retractionUnchecked as string;
  const keys = missed.map((r) => r.key);
  const n = keys.length;
  return [
    {
      rule: 'reference-retraction-unchecked',
      check: 'references',
      severity: 'info',
      message: `retraction check incomplete: ${reason}`,
      detail: `${n} matched ${n === 1 ? 'work was' : 'works were'} not checked for a retraction or withdrawal: ${keys.map((k) => `\`${k}\``).join(', ')}.`,
      fix: 'Run `overfull check` again later; only the works that were missed are asked about again.',
      data: { keys, reason },
    },
  ];
}

/** `reference-published-version`: the entry's arXiv record names a published DOI. */
export function publishedVersionProblems(
  results: RefResult[],
  byKey: Map<string, BibEntry>,
): Problem[] {
  const problems: Problem[] = [];
  for (const r of results) {
    const entry = byKey.get(r.key);
    const doi = r.matched?.doi;
    if (r.source !== 'arxiv' || !entry || !doi || doi.startsWith('10.48550/')) continue;
    if (r.status !== 'verified' && r.status !== 'mismatch') continue;
    // An entry that already carries a DOI points at a published version itself.
    if (identifiersOf(entry).doi || entry.fields.doi) continue;
    const location = locationOf(r, entry);
    problems.push({
      rule: 'reference-published-version',
      check: 'references',
      severity: 'info',
      message: `\`${r.key}\` is an arXiv preprint whose arXiv record names a published version (DOI ${doi})`,
      ...(location ? { location } : {}),
      detail:
        'The arXiv record of this paper gives a DOI for the published article. If you read the published version, cite that; if you read the preprint, keep this entry.',
      fix: `Run \`overfull cite ${doi}\`, use the key it prints in \`\\cite{}\`, and remove this entry if nothing else cites it.`,
      ...(entry.raw ? { evidence: entry.raw } : {}),
      data: { key: r.key, doi, ...(r.matched?.title ? { title: r.matched.title } : {}) },
    });
  }
  return problems;
}

interface DuplicateKey {
  kind: 'doi' | 'arxiv' | 'title';
  value: string;
}

function duplicateKeys(entry: BibEntry): DuplicateKey[] {
  const ids = identifiersOf(entry);
  const keys: DuplicateKey[] = [];
  if (ids.doi) keys.push({ kind: 'doi', value: ids.doi.toLowerCase() });
  if (ids.arxivId) keys.push({ kind: 'arxiv', value: ids.arxivId.toLowerCase() });
  const year = bibYear(entry);
  const title = normalizeTitle(entry.fields.title ?? '', true);
  // A very short title ("Introduction") says nothing about which work is meant.
  if (year !== undefined && title.length >= 12)
    keys.push({ kind: 'title', value: `${title}|${year}` });
  return keys;
}

const WHAT: Record<DuplicateKey['kind'], string> = {
  doi: 'the same DOI',
  arxiv: 'the same arXiv id',
  title: 'the same title and year',
};

/**
 * `reference-duplicate`: two entries for one work (same DOI, same arXiv id, or same
 * normalized title and year). Offline. Reported once per later entry, naming the first.
 */
export function duplicateProblems(entries: BibEntry[]): Problem[] {
  const first = new Map<string, BibEntry>();
  const problems: Problem[] = [];
  for (const entry of entries) {
    let reported = false;
    for (const k of duplicateKeys(entry)) {
      const id = `${k.kind}:${k.value}`;
      const earlier = first.get(id);
      if (!earlier) {
        first.set(id, entry);
        continue;
      }
      if (reported || earlier === entry) continue;
      reported = true;
      const location = locationOf(undefined, entry);
      problems.push({
        rule: 'reference-duplicate',
        check: 'references',
        severity: 'warning',
        message: `\`${entry.key}\` and \`${earlier.key}\` are the same work (${WHAT[k.kind]})`,
        ...(location ? { location } : {}),
        detail: `Both entries have ${WHAT[k.kind]}${k.kind === 'title' ? '' : `: ${k.value}`}. \`${earlier.key}\` comes first${earlier.line ? ` (line ${earlier.line}${earlier.file ? ` of ${earlier.file}` : ''})` : ''}.`,
        fix: `Keep one entry, use its key in every \`\\cite{}\`, and delete the other. If they are two different works (for example two editions), give them different titles or years.`,
        ...(entry.raw ? { evidence: entry.raw } : {}),
        data: { key: entry.key, duplicateOf: earlier.key, by: k.kind },
      });
    }
  }
  return problems;
}

/** `reference-uncited`: entries whose key no `\cite` uses. Only when `cited` is known. */
export function uncitedProblems(entries: BibEntry[], cited: string[]): Problem[] {
  const used = new Set(cited);
  return entries
    .filter((e) => !used.has(e.key))
    .map((entry) => {
      const location = locationOf(undefined, entry);
      return {
        rule: 'reference-uncited',
        check: 'references' as const,
        severity: 'info' as const,
        message: `\`${entry.key}\` is in the bibliography but no \`\\cite\` uses it`,
        ...(location ? { location } : {}),
        fix: 'Cite it where it belongs, or remove the entry if you do not need it.',
        data: { key: entry.key },
      };
    });
}

/**
 * True when an `author` field ends the list with `and others`, `et al.` or an ellipsis, so the
 * entry names only part of the authors. Braced names (`{Open et al Team}`) are left alone.
 */
export function truncatesAuthors(author: string | undefined): boolean {
  if (!author) return false;
  let top = '';
  let depth = 0;
  for (const c of author) {
    if (c === '{') depth++;
    else if (c === '}') depth = Math.max(0, depth - 1);
    else if (depth === 0) top += c;
  }
  const t = top.trim();
  return (
    /(?:^|\s)and\s+others$/i.test(t) ||
    /(?:^|[\s,])et\.?\s+al\.?$/i.test(t) ||
    /(?:\.{3}|…)$/.test(t)
  );
}

/**
 * `reference-truncated-authors`: the `author` field ends with `and others`, `et al.` or `...`.
 * Offline, from the .bib alone. Reported once per entry; the entry is never edited.
 */
export function truncatedAuthorsProblems(entries: BibEntry[]): Problem[] {
  const problems: Problem[] = [];
  for (const entry of entries) {
    const author = entry.fields.author;
    if (!truncatesAuthors(author)) continue;
    const location = locationOf(undefined, entry);
    problems.push({
      rule: 'reference-truncated-authors',
      check: 'references',
      severity: 'info',
      message: `\`${entry.key}\` lists only some of its authors (the author field ends with an abbreviation)`,
      ...(location ? { location } : {}),
      detail:
        'The author field ends with `and others`, `et al.` or an ellipsis, so the reference list cannot show every author, and a lookup cannot tell which authors you meant. Many exports from Google Scholar and arXiv do this.',
      fix: 'Replace the abbreviated list with the full author list from the publisher page, or run `overfull cite <doi>` to add a complete entry. Most venues accept `et al.` in the PDF, which the bibliography style adds by itself.',
      ...(entry.raw ? { evidence: entry.raw } : {}),
      data: { key: entry.key },
    });
  }
  return problems;
}

/**
 * Acronyms and mixed-case names (`BERT`, `GPT-4`, `ImageNet`) that sit outside braces in a
 * `title`, so a bibliography style that sets titles in sentence case would lowercase them.
 * Math, commands and braced text are skipped, and so is a title written in capitals.
 */
export function unprotectedAcronyms(title: string | undefined): string[] {
  if (!title) return [];
  let top = '';
  let depth = 0;
  let math = false;
  for (let i = 0; i < title.length; i++) {
    const c = title[i] as string;
    if (c === '\\') {
      i++;
      while (i + 1 < title.length && /[A-Za-z]/.test(title[i + 1] as string)) i++;
      top += ' ';
    } else if (c === '$') math = !math;
    else if (c === '{') depth++;
    else if (c === '}') depth = Math.max(0, depth - 1);
    else top += depth === 0 && !math ? c : ' ';
  }
  const letters = top.replace(/[^A-Za-z]/g, '');
  if (letters.length > 3 && letters === letters.toUpperCase()) return [];
  const found: string[] = [];
  for (const word of top.split(/[^A-Za-z0-9]+/)) {
    if ((word.match(/[A-Z]/g) ?? []).length >= 2 && !found.includes(word)) found.push(word);
  }
  return found;
}

/**
 * `reference-unprotected-acronym`: the title has acronyms outside braces. Offline, from the
 * .bib alone, once per entry; the entry is never edited.
 */
export function unprotectedAcronymProblems(entries: BibEntry[]): Problem[] {
  const problems: Problem[] = [];
  for (const entry of entries) {
    const words = unprotectedAcronyms(entry.fields.title);
    if (!words.length) continue;
    const location = locationOf(undefined, entry);
    const list = words.map((w) => `\`${w}\``).join(', ');
    problems.push({
      rule: 'reference-unprotected-acronym',
      check: 'references',
      severity: 'warning',
      message: `\`${entry.key}\` has a title with unprotected capitals: ${list}`,
      ...(location ? { location } : {}),
      detail:
        'Bibliography styles that use sentence case for titles (plain, abbrv, ieeetr and many conference styles) lowercase every capital that is not inside braces, so BERT is printed as Bert.',
      fix: `Put braces around the capitals in the title, for example \`{${words[0]}}\`. Ignore this if your style keeps titles as written.`,
      ...(entry.raw ? { evidence: entry.raw } : {}),
      data: { key: entry.key, words },
    });
  }
  return problems;
}
