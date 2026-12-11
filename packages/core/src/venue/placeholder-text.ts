/**
 * `placeholder-text`: filler left in the sources of a paper about to be submitted:
 * "Lorem ipsum" text, the `lipsum` package's `\lipsum` command, and `todonotes`
 * margin notes (`\todo`, `\missingfigure`), and the words `TODO`, `FIXME` and `XXX` written in
 * capitals (or as `\TODO`/`\FIXME`-style macros). Comments are ignored. Every profile runs it,
 * as a warning: nothing here is rewritten and no text of the paper is printed.
 *
 * With a PDF, the pages are read too: filler or a capitalised marker that shows in the PDF but
 * that no scanned source line explains (text from a package, a generated file or an input that
 * was not given) is reported with its page number.
 */
import type { Problem } from '../types.js';
import { dropAllowed, isAllowed } from './leftover-allow.js';
import { grepTex } from './tex.js';
import type { VenueContext } from './types.js';

const LOREM = /\blorem\s+ipsum\b/i;
const LIPSUM = /\\lipsum(?![A-Za-z@])/;
// Not a note when the command is being (re)defined: `\newcommand{\todo}[1]{}` silences it.
const TODO_NOTE =
  /(?<!\\(?:(?:re|provide)?newcommand|DeclareRobustCommand|def|let)\*?\s*\{?)\\(?:todo|missingfigure)(?![A-Za-z@])/;

const TODO_WORD =
  /(?<![A-Za-z\\@])(?:TODO|FIXME|XXX)(?![A-Za-z@])|\\(?:TODO|FIXME|XXX)(?![A-Za-z@])/;

const KINDS: { re: RegExp; what: string; fix: string }[] = [
  {
    re: LOREM,
    what: '"Lorem ipsum" filler text',
    fix: 'Replace the filler with the real text or remove it',
  },
  {
    re: LIPSUM,
    what: 'a `\\lipsum` filler command',
    fix: 'Replace `\\lipsum` with the real text or remove it',
  },
  {
    re: TODO_NOTE,
    what: 'a `todonotes` note',
    fix: 'Resolve the note and delete it, or load `todonotes` with the `disable` option',
  },
  {
    re: TODO_WORD,
    what: 'a TODO/FIXME/XXX marker',
    fix: 'Do what the marker says and delete it',
  },
];

export function placeholderTextProblems(ctx: VenueContext, allow?: readonly string[]): Problem[] {
  const files = ctx.texFiles ?? [];
  const out: Problem[] = [];
  for (const { re, what, fix } of KINDS) {
    const all = grepTex(files, re);
    const hits = dropAllowed(grepTex(files, re, { skipLiteral: true }), allow);
    if (!all.length) out.push(...pdfPageProblems(ctx, re, what, fix, allow));
    for (const hit of hits) {
      out.push({
        rule: 'placeholder-text',
        check: 'venue',
        severity: 'warning',
        message: `${what} in the sources`,
        location: { file: hit.file, line: hit.line },
        fix,
      });
    }
  }
  return out;
}

/** Filler that shows in the PDF text although no source line has it: one problem per page. */
function pdfPageProblems(
  ctx: VenueContext,
  re: RegExp,
  what: string,
  fix: string,
  allow?: readonly string[],
): Problem[] {
  if (re === LIPSUM || re === TODO_NOTE) return []; // commands never appear in PDF text
  const out: Problem[] = [];
  for (const page of ctx.facts?.pages ?? []) {
    const m = re.exec(page.text);
    if (!m || isAllowed(m[0], allow)) continue;
    out.push({
      rule: 'placeholder-text',
      check: 'venue',
      severity: 'warning',
      message: `${what} shows on page ${page.number} of the PDF`,
      location: { page: page.number },
      fix,
    });
  }
  return out;
}
