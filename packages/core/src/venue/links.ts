import { codePointColumn, type Problem } from '../types.js';
import { authorNames } from './anonymity.js';
import { stripComments } from './tex.js';
import type { VenueContext } from './types.js';

const URL_RE = /https?:\/\/[^\s{}\\|<>"^`]+/gi;

/** Anonymizing services: links to these are fine in a double-blind submission. */
const ANONYMIZERS = ['anonymous.4open.science'];

/** Code-hosting sites where the first path segment is a user or organization name. */
export const USER_HOSTS = ['github.com', 'gitlab.com', 'bitbucket.org'];

/**
 * Text that presents a link as the authors' own: "our code", "we release", "code is
 * available at". Checked on the link's line and the line before.
 */
const OWN_LINK =
  /\b(?:our|my)\s+(?:code(?:base)?|implementation|repository|repo|project(?:\s+page)?|website|web\s*page|homepage|page|data(?:set)?s?|models?|tool(?:kit)?|library|software|benchmark|demo)\b|\b(?:we|I)\s+(?:release|publish|provide|open[- ]?source|share|make\s+(?:\S+\s+){0,3}available)\b|\bcode\s+(?:is|will\s+be)\s+(?:publicly\s+)?(?:available|released)\b/i;

/** What a link points to, and whose it is when the URL names someone. */
interface Target {
  what: string;
  /** User or organization the URL names: `jdoe` of github.com/jdoe, jdoe.github.io, ~jdoe. */
  owner?: string;
}

function target(url: URL): Target | undefined {
  const host = url.hostname.toLowerCase().replace(/^www\./, '');
  if (ANONYMIZERS.some((a) => host === a || host.endsWith(`.${a}`))) return undefined;
  if (host === 'osf.io' && url.searchParams.has('view_only')) return undefined;
  const tilde = /\/~([^/]+)/.exec(url.pathname)?.[1];
  if (USER_HOSTS.includes(host)) {
    const user = url.pathname.split('/').filter(Boolean)[0];
    // An account made for the submission ("anonymous-cvpr", "anon-2027") names nobody.
    if (user && /^anon(?:ymous|ymized)?(?:[-_.\d]|$)/i.test(user)) return undefined;
    return user ? { what: `a ${host} page of "${user}"`, owner: user } : undefined;
  }
  const pages = /^([^.]+)\.(?:github|gitlab)\.io$/.exec(host);
  if (pages) return { what: `a personal page (${host})`, owner: pages[1] as string };
  if (host === 'sites.google.com') {
    const site = /^\/(?:site|view)\/([^/]+)/.exec(url.pathname)?.[1];
    return { what: 'a personal Google Sites page', ...(site ? { owner: site } : {}) };
  }
  if (tilde) return { what: 'a personal page (a ~user path)', owner: tilde };
  if (/(^|\.)(edu|ac\.[a-z]{2}|edu\.[a-z]{2})$/.test(host))
    return { what: `an institutional page (${host})` };
  return undefined;
}

/** Letters only, lower case, without accents: "Jöns-Jakob" → "jonsjakob". */
function letters(s: string): string {
  return s
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/[^a-z0-9]/g, '');
}

/** Who the authors are, as far as the project tells: git remote owners and author names. */
interface Identities {
  owners: Set<string>;
  people: { name: string; exact: Set<string>; contained: Set<string> }[];
}

/**
 * Account names a person may use: "Jane Q. Doe" gives janedoe, jdoe, doejane, janed (whole
 * owner name, or its start when 4 letters or more) and doe… (inside the owner name, for a
 * surname or full name of 5 letters or more).
 */
function person(name: string) {
  const words = name
    .split(/[\s~.]+/)
    .map(letters)
    .filter(Boolean);
  const first = words[0] ?? '';
  const last = words[words.length - 1] ?? '';
  const exact = new Set<string>();
  const contained = new Set<string>();
  if (words.length >= 2 && first && last) {
    for (const h of [
      `${first}${last}`,
      `${first[0]}${last}`,
      `${last}${first}`,
      `${first}${last[0]}`,
    ])
      exact.add(h);
    if (`${first}${last}`.length >= 5) contained.add(`${first}${last}`);
  }
  if (last.length >= 5) contained.add(last);
  return { name, exact, contained };
}

function identities(ctx: VenueContext): Identities {
  const names = authorNames(ctx.texFiles ?? []);
  const pdfAuthor = ctx.facts?.info.author ?? ctx.facts?.xmp.creators?.join(', ');
  if (pdfAuthor && !/anonym/i.test(pdfAuthor))
    names.push(
      ...pdfAuthor
        .split(/[,;&]|\band\b/)
        .map((n) => n.trim())
        .filter(Boolean),
    );
  return {
    owners: new Set((ctx.repoOwners ?? []).map((o) => o.toLowerCase())),
    people: names.map(person).filter((p) => p.exact.size || p.contained.size),
  };
}

/** Why `owner` is one of the authors, or undefined when nothing says so. */
function whoseLink(owner: string, ids: Identities): string | undefined {
  if (ids.owners.has(owner.toLowerCase())) return `"${owner}" owns this project's git remote`;
  const o = letters(owner);
  for (const p of ids.people) {
    const starts = [...p.exact].some((h) => o === h || (h.length >= 4 && o.startsWith(h)));
    if (starts || [...p.contained].some((h) => o.includes(h)))
      return `"${owner}" looks like the author ${p.name}`;
  }
  return undefined;
}

/**
 * `anonymity-link`: links in the source that can identify the authors. A link to a
 * repository or personal page is reported when its owner is the owner of the project's git
 * remote or looks like an author's name (from `\author` or the PDF metadata), or when the
 * text presents it as the authors' own ("our code", "we release"). Links to other people's
 * repositories (a library the paper uses) are not. With nothing to compare with (no git
 * remote, no names), every such link is reported, since the check cannot tell whose it is.
 * Class and style files are not read; links to anonymizing services are allowed.
 */
export function anonymityLinkProblems(ctx: VenueContext): Problem[] {
  const ids = identities(ctx);
  const known = ids.owners.size > 0 || ids.people.length > 0;
  const out: Problem[] = [];
  for (const f of ctx.texFiles ?? []) {
    if (/\.(cls|sty)$/i.test(f.path)) continue;
    const lines = stripComments(f.content).split('\n');
    lines.forEach((line, i) => {
      for (const m of line.matchAll(URL_RE)) {
        const raw = m[0].replace(/[.,;:)\]]+$/, '');
        let url: URL;
        try {
          url = new URL(raw);
        } catch {
          continue;
        }
        const t = target(url);
        if (!t) continue;
        const own = OWN_LINK.test(`${lines[i - 1] ?? ''}\n${line}`)
          ? 'the text presents it as the authors’ own'
          : undefined;
        const because = (t.owner ? whoseLink(t.owner, ids) : undefined) ?? own;
        if (known && !because) continue;
        out.push({
          rule: 'anonymity-link',
          check: 'venue',
          severity: 'warning',
          message: `Link to ${t.what} can identify the authors: ${raw.slice(0, 80)}`,
          location: {
            file: f.path,
            line: i + 1,
            column: codePointColumn(line, m.index ?? 0),
            end_line: i + 1,
            end_column: codePointColumn(line, (m.index ?? 0) + raw.length),
          },
          detail: because
            ? `Reported because ${because}.`
            : 'Overfull found no git remote and no author names to compare the link with, so it cannot tell whose it is.',
          fix: 'Use an anonymized copy (e.g. anonymous.4open.science), or remove the link for the review version. Ignore this if the link is not yours',
          data: { url: raw, ...(t.owner ? { owner: t.owner } : {}) },
        });
      }
    });
  }
  return out;
}
