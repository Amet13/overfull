/**
 * The `venue.leftoversAllow` list: macros and words the author keeps on purpose, so the
 * leftover rules (`placeholder-text`, `leftover-color`, `draft-leftovers`) do not report them.
 * An entry with a backslash (`\todo`, `\hl`) allows that macro; a bare word (`XXX`, `red`,
 * `lipsum`) allows that word, case-sensitively. Matching is on the text a rule matched,
 * never on the surrounding paper text.
 */

/** Tokens of a matched snippet: its macros (with the backslash) and its words. */
function tokens(match: string): Set<string> {
  const out = new Set<string>();
  for (const m of match.matchAll(/\\[A-Za-z@]+|[A-Za-z]+/g)) {
    out.add(m[0]);
    if (m[0].startsWith('\\')) for (const w of m[0].matchAll(/[A-Za-z]+/g)) out.add(w[0]);
  }
  return out;
}

/** True when `match` contains an allowed macro or word. */
export function isAllowed(match: string, allow: readonly string[] | undefined): boolean {
  if (!allow?.length) return false;
  const have = tokens(match);
  return allow.some((entry) => have.has(entry));
}

/** Drops hits whose matched text is allowed. */
export function dropAllowed<T extends { match: string }>(
  hits: T[],
  allow: readonly string[] | undefined,
): T[] {
  return allow?.length ? hits.filter((h) => !isAllowed(h.match, allow)) : hits;
}
