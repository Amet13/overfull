/** Builds clean BibEntry values from index metadata, with generated citation keys. */

import { parseNames } from '../bib/names.js';
import { type BibEntry, parseBib } from '../bib/parse.js';
import { texToPlain } from '../bib/tex.js';
import { foldText, normalizeTitle, stripMarkup } from './normalize.js';
import { sha256Hex } from './sha256.js';
import type { WorkRecord } from './types.js';

const STOPWORDS = new Set([
  'a',
  'an',
  'the',
  'on',
  'of',
  'in',
  'for',
  'and',
  'to',
  'with',
  'at',
  'by',
  'from',
  'towards',
  'toward',
  'via',
  'is',
  'are',
  'do',
  'does',
  'how',
  'what',
  'why',
  'when',
  'can',
  'we',
  'all',
  'into',
  'about',
  'over',
  'under',
  'using',
  'der',
  'die',
  'das',
  'le',
  'la',
  'les',
  'zur',
  'uber',
]);

function asciiWord(s: string): string {
  return foldText(s).replace(/[^a-z0-9]/g, '');
}

/**
 * `<first author surname><year><first significant title word>`, lowercase
 * ASCII: `ongaro2014search`, `vaswani2017attention`, `godel1931formal`.
 */
export function generateKey(entry: Pick<BibEntry, 'fields'>): string {
  const [first] = parseNames(entry.fields.author ?? entry.fields.editor);
  const surname = first
    ? asciiWord(
        first.corporate
          ? (first.family.split(/\s+/)[0] ?? '')
          : (first.family.split(/\s+/).pop() ?? ''),
      )
    : '';
  const year = /\d{4}/.exec(entry.fields.year ?? entry.fields.date ?? '')?.[0] ?? '';
  const words = foldText(texToPlain(entry.fields.title ?? ''))
    .split(/[^a-z0-9]+/)
    .filter(Boolean);
  const word = words.find((w) => !STOPWORDS.has(w) && w.length > 1) ?? words[0] ?? '';
  return `${surname || 'anon'}${year}${word}`;
}

const NAMED_ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: '\u00a0',
  ndash: '–',
  mdash: '—',
};

/** Decodes HTML entities that indexes leave in metadata (`&amp;`, `&#39;`, `&#x2014;`). */
export function htmlUnescape(s: string): string {
  return s.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (whole, name: string) => {
    if (name[0] === '#') {
      const code =
        name[1] === 'x' || name[1] === 'X'
          ? Number.parseInt(name.slice(2), 16)
          : Number(name.slice(1));
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff
        ? String.fromCodePoint(code)
        : whole;
    }
    const lower = name.toLowerCase();
    return Object.hasOwn(NAMED_ENTITIES, lower) ? (NAMED_ENTITIES[lower] as string) : whole;
  });
}

/** Removes emoji and pictographs (with their variation selectors and joiners), tidying spaces. */
export function stripPictographs(s: string): string {
  const out = s.replace(
    /\p{Extended_Pictographic}|[\u{1F3FB}-\u{1F3FF}]|\u200d|\ufe0e|\ufe0f/gu,
    '',
  );
  return out === s
    ? s
    : out
        .replace(/ {2,}/g, ' ')
        .replace(/\s+([}.,;:!?])/g, '$1')
        .trim();
}

/**
 * Escapes the TeX specials in a value that is mostly plain text but may already
 * contain TeX (publisher BibTeX): unescaped `&`, `%`, `#` get a backslash, and
 * `_` outside `$…$` too. Existing macros and math are kept.
 */
export function escapeLooseTex(s: string): string {
  let out = '';
  let math = false;
  for (let i = 0; i < s.length; i++) {
    const c = s[i] as string;
    const escaped = i > 0 && s[i - 1] === '\\';
    if (c === '$' && !escaped) math = !math;
    if (!escaped && (c === '&' || c === '%' || c === '#' || (c === '_' && !math))) out += '\\';
    out += c;
  }
  return out;
}

/** Fields that hold plain text (not names, numbers, URLs or identifiers). */
const TEXT_FIELDS = new Set([
  'title',
  'booktitle',
  'journal',
  'journaltitle',
  'publisher',
  'series',
  'collection',
  'school',
  'institution',
  'organization',
]);

/** Cleans one value from an index: HTML entities decoded, emoji removed. */
function cleanValue(v: string): string {
  return stripPictographs(htmlUnescape(v));
}

/** Escapes plain text from an index (titles, venues, names) for BibTeX/LaTeX. */
export function escapeTex(s: string): string {
  return s.replace(/[\\{}&%$#_^~]/g, (c) => {
    if (c === '\\') return '\\textbackslash{}';
    if (c === '^') return '\\^{}';
    if (c === '~') return '\\~{}';
    return `\\${c}`;
  });
}

const CROSSREF_TYPES: Record<string, string> = {
  'journal-article': 'article',
  'article-journal': 'article',
  'proceedings-article': 'inproceedings',
  'paper-conference': 'inproceedings',
  'book-chapter': 'incollection',
  chapter: 'incollection',
  book: 'book',
  monograph: 'book',
  'edited-book': 'book',
  dissertation: 'phdthesis',
  thesis: 'phdthesis',
  report: 'techreport',
  'Journal Articles': 'article',
  'Conference and Workshop Papers': 'inproceedings',
  'Parts in Books or Collections': 'incollection',
  'Books and Theses': 'book',
  article: 'article',
};

function bibType(record: WorkRecord): string {
  if (record.source === 'arxiv') return 'misc';
  const type = record.type ?? '';
  return Object.hasOwn(CROSSREF_TYPES, type) ? (CROSSREF_TYPES[type] as string) : 'misc';
}

/**
 * Full names for dblp's short venue names ("NIPS", "J. Mach. Learn. Res."), so an entry
 * built from a dblp record reads as a publisher's would. dblp's volume suffix ("ECCV (1)")
 * is dropped. Other venues are written as the index gives them.
 */
const DBLP_VENUES: Record<string, string> = {
  NIPS: 'Advances in Neural Information Processing Systems',
  NeurIPS: 'Advances in Neural Information Processing Systems',
  ICLR: 'International Conference on Learning Representations (ICLR)',
  ICML: 'International Conference on Machine Learning (ICML)',
  CVPR: 'Conference on Computer Vision and Pattern Recognition (CVPR)',
  ICCV: 'International Conference on Computer Vision (ICCV)',
  ECCV: 'European Conference on Computer Vision (ECCV)',
  ACL: 'Annual Meeting of the Association for Computational Linguistics (ACL)',
  EMNLP: 'Conference on Empirical Methods in Natural Language Processing (EMNLP)',
  NAACL:
    'Conference of the North American Chapter of the Association for Computational Linguistics (NAACL)',
  'NAACL-HLT':
    'Conference of the North American Chapter of the Association for Computational Linguistics (NAACL)',
  AAAI: 'AAAI Conference on Artificial Intelligence (AAAI)',
  IJCAI: 'International Joint Conference on Artificial Intelligence (IJCAI)',
  AISTATS: 'International Conference on Artificial Intelligence and Statistics (AISTATS)',
  KDD: 'ACM SIGKDD Conference on Knowledge Discovery and Data Mining (KDD)',
  COLT: 'Conference on Learning Theory (COLT)',
  UAI: 'Conference on Uncertainty in Artificial Intelligence (UAI)',
  OSDI: 'USENIX Symposium on Operating Systems Design and Implementation (OSDI)',
  SOSP: 'ACM Symposium on Operating Systems Principles (SOSP)',
  NSDI: 'USENIX Symposium on Networked Systems Design and Implementation (NSDI)',
  'USENIX ATC': 'USENIX Annual Technical Conference (USENIX ATC)',
  'J. Mach. Learn. Res.': 'Journal of Machine Learning Research',
  'Trans. Mach. Learn. Res.': 'Transactions on Machine Learning Research',
  'Trans. Assoc. Comput. Linguistics':
    'Transactions of the Association for Computational Linguistics',
  'Comput. Linguistics': 'Computational Linguistics',
  'Commun. ACM': 'Communications of the ACM',
  'J. ACM': 'Journal of the ACM',
  'ACM Comput. Surv.': 'ACM Computing Surveys',
  'Proc. VLDB Endow.': 'Proceedings of the VLDB Endowment',
  'Neural Comput.': 'Neural Computation',
  'Mach. Learn.': 'Machine Learning',
  'Artif. Intell.': 'Artificial Intelligence',
  'Int. J. Comput. Vis.': 'International Journal of Computer Vision',
  'IEEE Trans. Pattern Anal. Mach. Intell.':
    'IEEE Transactions on Pattern Analysis and Machine Intelligence',
  'Nat.': 'Nature',
};

function venueName(record: WorkRecord): string | undefined {
  if (!record.venue || record.source !== 'dblp') return record.venue;
  let venue = record.venue;
  // "ECCV (1)" → "ECCV", without a regular expression that backtracks on long input.
  const open = venue.lastIndexOf(' (');
  if (open > 0 && venue.endsWith(')') && /^\d+$/.test(venue.slice(open + 2, -1))) {
    venue = venue.slice(0, open).trimEnd();
  }
  return Object.hasOwn(DBLP_VENUES, venue) ? (DBLP_VENUES[venue] as string) : venue;
}

function authorField(record: WorkRecord): string {
  return record.authors
    .map((a) =>
      a.given
        ? `${escapeTex(cleanValue(a.family))}, ${escapeTex(cleanValue(a.given))}`
        : `{${escapeTex(cleanValue(a.family))}}`,
    )
    .join(' and ');
}

/** BibEntry from a normalized record (used when no publisher BibTeX is available). */
export function entryFromRecord(record: WorkRecord): BibEntry {
  const type = bibType(record);
  const fields: Record<string, string> = {};
  if (record.authors.length) fields.author = authorField(record);
  fields.title = escapeTex(cleanValue(stripMarkup(record.title)));
  const venue = venueName(record);
  if (venue && record.source !== 'arxiv') {
    fields[type === 'inproceedings' || type === 'incollection' ? 'booktitle' : 'journal'] =
      escapeTex(cleanValue(venue));
  }
  const year = record.years.length ? Math.min(...record.years) : undefined;
  if (year) fields.year = String(year);
  if (record.doi && !record.doi.startsWith('10.48550/')) fields.doi = record.doi;
  if (record.arxivId) {
    fields.eprint = record.arxivId;
    fields.archiveprefix = 'arXiv';
    fields.url = `https://arxiv.org/abs/${record.arxivId}`;
  } else if (record.url && !record.doi) {
    fields.url = record.url;
  }
  const entry: BibEntry = { key: '', type, fields, line: 0, raw: '' };
  entry.key = generateKey(entry);
  return entry;
}

const DROP_FIELDS = new Set([
  'issn',
  'abstract',
  'abstractnote',
  'keywords',
  'copyright',
  'language',
  'month',
]);

/**
 * Control words a publisher's BibTeX value may keep: accents and special letters,
 * font and formatting commands, and text symbols. Every one only typesets text.
 * Anything else (`\input`, `\pdfextension`, `\directlua`, `\csname`, any
 * engine primitive) loses its backslash. An allowlist, because TeX engines have
 * hundreds of primitives that read, write or embed files, and a denylist misses some.
 */
const TEXT_MACROS = new Set([
  // Accents and special letters (`\c{c}`, `\v{s}`, `{\ss}`, `{\o}`).
  'c',
  'd',
  'b',
  'H',
  'k',
  'r',
  't',
  'u',
  'v',
  'i',
  'j',
  'l',
  'L',
  'o',
  'O',
  'ae',
  'AE',
  'oe',
  'OE',
  'aa',
  'AA',
  'ss',
  'SS',
  'dh',
  'DH',
  'dj',
  'DJ',
  'th',
  'TH',
  'ng',
  'NG',
  // Fonts and formatting.
  'textit',
  'textbf',
  'textsc',
  'textrm',
  'textsf',
  'texttt',
  'textup',
  'textsl',
  'textmd',
  'textnormal',
  'emph',
  'textsuperscript',
  'textsubscript',
  'mathrm',
  'mathit',
  'mathbf',
  'mathsf',
  'mathtt',
  'mathcal',
  'mathbb',
  'mathfrak',
  'it',
  'bf',
  'em',
  'sc',
  'rm',
  'sf',
  'tt',
  'sl',
  'upshape',
  'itshape',
  'bfseries',
  'scshape',
  // Text symbols (CrossRef writes many of these).
  'textendash',
  'textemdash',
  'textquoteright',
  'textquoteleft',
  'textquotedblleft',
  'textquotedblright',
  'textquotesingle',
  'textregistered',
  'texttrademark',
  'textcopyright',
  'textdegree',
  'textasciitilde',
  'textasciicircum',
  'textbackslash',
  'textunderscore',
  'textbar',
  'textless',
  'textgreater',
  'textbullet',
  'textperiodcentered',
  'textellipsis',
  'textmu',
  'ldots',
  'dots',
  'S',
  'P',
  'dag',
  'ddag',
  'pounds',
  'copyright',
  'guillemotleft',
  'guillemotright',
  'TeX',
  'LaTeX',
]);

/** Control words allowed inside `$…$` on top of `TEXT_MACROS`: symbols and math layout. */
const MATH_MACROS = new Set([
  ...'alpha beta gamma delta epsilon varepsilon zeta eta theta vartheta iota kappa lambda mu nu xi pi varpi rho varrho sigma varsigma tau upsilon phi varphi chi psi omega'.split(
    ' ',
  ),
  ...'Gamma Delta Theta Lambda Xi Pi Sigma Upsilon Phi Psi Omega'.split(' '),
  ...'upalpha upbeta upgamma updelta upepsilon upmu uppi upsigma uptau upphi upomega'.split(' '),
  ...'times cdot pm mp div ast star circ bullet leq geq le ge neq ne approx sim simeq cong equiv propto ll gg'.split(
    ' ',
  ),
  ...'infty partial nabla sum prod int oint sqrt frac dfrac tfrac binom log ln exp sin cos tan lim sup inf max min det'.split(
    ' ',
  ),
  ...'to rightarrow leftarrow Rightarrow Leftarrow leftrightarrow Leftrightarrow mapsto uparrow downarrow'.split(
    ' ',
  ),
  ...'in notin ni subset subseteq supset supseteq cup cap setminus emptyset varnothing forall exists neg lnot land lor wedge vee'.split(
    ' ',
  ),
  ...'ell hbar imath jmath prime cdots vdots ddots langle rangle lbrace rbrace lfloor rfloor lceil rceil mid vert Vert parallel perp'.split(
    ' ',
  ),
  ...'hat tilde bar vec dot ddot breve check acute grave overline underline widehat widetilde overrightarrow'.split(
    ' ',
  ),
  ...'left right big Big bigl bigr Bigl Bigr text mathnormal operatorname boldsymbol quad qquad'.split(
    ' ',
  ),
  // CrossRef's spelling of punctuation in math (`$\mathsemicolon$`, `$\less$`).
  ...'less greater mathsemicolon mathcolon mathplus mathhyphen mathslash'.split(' '),
]);

/**
 * Control symbols (backslash and one non-letter) that are kept: accents
 * (`\"o`, `\'e`), escaped specials (`\&`, `\%`, `\_`, `\$`, `\{`), spacing and
 * line breaks. `\@` and `\^^` forms are not among them.
 */
const CONTROL_SYMBOLS = new Set([...'"\'`^~=.&%#_{},;:!-/ |\\$'.split(''), '\n', '\t']);

/**
 * Makes a publisher-supplied BibTeX value safe to typeset with an allowlist.
 * A .bib value is typeset by LaTeX, and DOI metadata is free text (any Zenodo
 * record can carry `\pdfextension obj file{…}`), so only the control sequences
 * in `TEXT_MACROS` (and `MATH_MACROS` inside `$…$`) and harmless control
 * symbols keep their backslash; every other `\name` becomes
 * `\textbackslash{}name`. `^^` (TeX's way of writing any character, such as
 * `^^5c` for a backslash) is escaped. Accents and formatting (`\"o`,
 * `\textit{…}`, `$x^2$`) are kept.
 */
export function sanitizeTexValue(value: string): string {
  let out = '';
  let math = false;
  let endsInWord = false;
  for (let i = 0; i < value.length; ) {
    const c = value[i] as string;
    endsInWord = false;
    if (c === '^' && value[i + 1] === '^') {
      out += '\\textasciicircum{}\\textasciicircum{}';
      i += 2;
      continue;
    }
    if (c === '$') math = !math;
    if (c !== '\\') {
      out += c;
      i++;
      continue;
    }
    const word = /^[A-Za-z]+/.exec(value.slice(i + 1))?.[0];
    if (word) {
      const allowed = TEXT_MACROS.has(word) || (math && MATH_MACROS.has(word));
      out += allowed ? `\\${word}` : `\\textbackslash{}${word}`;
      endsInWord = allowed;
      i += 1 + word.length;
      continue;
    }
    const next = value[i + 1];
    const caretPair = next === '^' && value[i + 2] === '^';
    if (next !== undefined && CONTROL_SYMBOLS.has(next) && !caretPair) {
      out += `\\${next}`;
      i += 2;
      continue;
    }
    // A lone backslash (at the end, before `^^`, or before a symbol not allowed).
    out += '\\textbackslash{}';
    i++;
  }
  // `\i` at the very end must not merge with the letters that follow in the .bbl.
  return endsInWord ? `${out}{}` : out;
}

/**
 * Normalizes BibTeX served by doi.org: one entry, cleaned fields (`–` → `--`
 * in pages, publisher URL kept, noise like ISSN dropped, dangerous TeX
 * neutralized by `sanitizeTexValue`), generated key.
 */
export function entryFromPublisherBibtex(bibtex: string, doi: string): BibEntry | null {
  const [parsed] = parseBib(bibtex);
  if (!parsed?.fields.title) return null;
  const fields: Record<string, string> = {};
  for (const [name, value] of Object.entries(parsed.fields)) {
    if (DROP_FIELDS.has(name)) continue;
    // Publisher BibTeX is TeX-ish text with HTML entities left in (`&amp;`) and
    // sometimes emoji: decode, drop pictographs, escape loose specials, defuse macros.
    const decoded = cleanValue(value);
    const clean = sanitizeTexValue(TEXT_FIELDS.has(name) ? escapeLooseTex(decoded) : decoded);
    fields[name] = name === 'pages' ? clean.replace(/\s*[–—-]+\s*/g, '--') : clean;
  }
  fields.doi = doi;
  if (fields.url && isDoiOrgUrl(fields.url)) delete fields.url;
  // `collection` is not a BibTeX or biblatex field (some publishers' BibTeX has it,
  // often next to a `series` with the same value): keep it only as `series`.
  if (fields.collection) {
    fields.series ??= fields.collection;
    delete fields.collection;
  }
  const entry: BibEntry = { key: '', type: parsed.type, fields, line: 0, raw: '' };
  entry.key = generateKey(entry);
  return entry;
}

/** BibTeX field that records how an entry was added (`overfull cite`). */
export const PROVENANCE_FIELD = 'x-overfull';

/**
 * The string the provenance hash covers: type, key, normalized title, authors,
 * year, DOI and eprint. Editing any of them after `overfull cite` breaks the hash.
 */
export function provenanceCanonical(entry: Pick<BibEntry, 'type' | 'key' | 'fields'>): string {
  const f = entry.fields;
  const ws = (v: string | undefined) => (v ?? '').replace(/\s+/g, ' ').trim();
  return [
    entry.type.toLowerCase(),
    entry.key,
    normalizeTitle(f.title ?? '', true),
    ws(f.author),
    ws(f.year ?? f.date),
    ws(f.doi).toLowerCase(),
    ws(f.eprint).toLowerCase(),
  ].join('\u001f');
}

/** First 12 hex digits of SHA-256 over `provenanceCanonical(entry)`. */
export function provenanceHash(entry: Pick<BibEntry, 'type' | 'key' | 'fields'>): string {
  return sha256Hex(provenanceCanonical(entry)).slice(0, 12);
}

/**
 * Records where an entry came from: `x-overfull = {cite <source> <yyyy-mm-dd> <hash>}`.
 * The hash makes later edits to the entry evident (it is tamper-evident, not
 * authentication: anyone can recompute it). BibTeX and biber ignore unknown
 * fields; with `requireProvenance` the references check accepts unverified
 * entries only with a valid marker.
 */
export function markCited(
  entry: BibEntry,
  source: string,
  date: Date | string = new Date(),
): BibEntry {
  const day = typeof date === 'string' ? date : date.toISOString().slice(0, 10);
  return {
    ...entry,
    fields: {
      ...entry.fields,
      [PROVENANCE_FIELD]: `cite ${source} ${day} ${provenanceHash(entry)}`,
    },
  };
}

/**
 * The `x-overfull = {cite … <hash>}` provenance of an entry, when it has one
 * whose hash matches the entry as it is now. A missing or wrong hash (a
 * hand-written or edited entry) counts as no provenance.
 */
export function provenanceOf(entry: Pick<BibEntry, 'type' | 'key' | 'fields'>): string | undefined {
  const value = entry.fields[PROVENANCE_FIELD]?.replace(/\s+/g, ' ').trim();
  const m = value ? /^cite\s+\S+\s+\d{4}-\d{2}-\d{2}\s+([0-9a-f]{12})$/i.exec(value) : null;
  if (!m || (m[1] as string).toLowerCase() !== provenanceHash(entry)) return undefined;
  return value;
}

/** An entry the author vouches for: `note = {overfull: author-provided}` (agents must not add it). */
export function isAuthorProvided(entry: Pick<BibEntry, 'fields'>): boolean {
  return /overfull\s*:\s*author-provided/i.test(
    `${entry.fields.note ?? ''} ${entry.fields.annote ?? ''}`,
  );
}

/** True for a doi.org (or dx.doi.org) link; the host is compared, not searched for. */
function isDoiOrgUrl(value: string): boolean {
  try {
    const host = new URL(value.trim()).hostname.toLowerCase();
    return host === 'doi.org' || host === 'dx.doi.org';
  } catch {
    return false;
  }
}
