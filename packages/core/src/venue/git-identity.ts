import type { Problem } from '../types.js';
import type { VenueContext } from './types.js';

const MAX_REPORTED = 10;

const escapeRe = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** A name of two or more words, each with letters, as in git's `user.name`. */
function isFullName(name: string): boolean {
  const words = name.trim().split(/\s+/);
  return words.length >= 2 && words.every((w) => /\p{L}{2,}/u.test(w));
}

/** Matches `needle` as a whole word, ignoring case and runs of white space. */
function wordRegex(needle: string, notAfter = ''): RegExp {
  const body = needle.trim().split(/\s+/).map(escapeRe).join('\\s+');
  return new RegExp(`(?<![\\p{L}\\p{N}${notAfter}])${body}(?![\\p{L}\\p{N}])`, 'iu');
}

/**
 * `anonymity-git-identity`: the name in the project's git `user.name`, or the owner of its
 * git remote, written in the PDF metadata or page text. These are the sources the link check
 * uses, so the check needs a git repository. A remote owner inside a URL or an e-mail address
 * is left to `anonymity-link`.
 */
export function gitIdentityProblems(ctx: VenueContext): Problem[] {
  const facts = ctx.facts;
  if (!facts) return [];
  const names = (ctx.gitUserNames ?? []).filter(isFullName);
  const owners = (ctx.repoOwners ?? []).filter((o) => o.length >= 4);
  if (!names.length && !owners.length) return [];
  const fields: [string, string | undefined, number?][] = [
    ['Title', facts.info.title],
    ['Subject', facts.info.subject],
    ['Keywords', facts.info.keywords],
    ['Creator', facts.info.creator],
    ['Producer', facts.info.producer],
    ...facts.pages.map((p): [string, string, number] => [
      `page ${p.number} text`,
      p.text,
      p.number,
    ]),
  ];
  const needles = [
    ...names.map((n) => ({ who: n, kind: 'git user name', re: wordRegex(n) })),
    ...owners.map((o) => ({ who: o, kind: 'git remote owner', re: wordRegex(o, '/@.') })),
  ];
  const problems: Problem[] = [];
  const seen = new Set<string>();
  for (const [field, value, page] of fields) {
    if (!value) continue;
    for (const n of needles) {
      const key = `${field}\0${n.who}`;
      if (seen.has(key) || !n.re.test(value)) continue;
      seen.add(key);
      problems.push({
        rule: 'anonymity-git-identity',
        check: 'venue',
        severity: 'error',
        message: `PDF ${field} contains the ${n.kind} "${n.who}"`,
        ...(page ? { location: { page } } : {}),
        fix: 'Remove the name from the text or metadata for the review version',
        data: { field, name: n.who, source: n.kind },
      });
      if (problems.length >= MAX_REPORTED) return problems;
    }
  }
  return problems;
}
