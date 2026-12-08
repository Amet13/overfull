/**
 * `placeholder-text`: filler left in the sources of a paper about to be submitted:
 * "Lorem ipsum" text, the `lipsum` package's `\lipsum` command, and `todonotes`
 * margin notes (`\todo`, `\missingfigure`), and the words `TODO`, `FIXME` and `XXX` written in
 * capitals (or as `\TODO`/`\FIXME`-style macros). Comments are ignored. Every profile runs it,
 * as a warning: nothing here is rewritten and no text of the paper is printed.
 */
import type { Problem } from '../types.js';
import { grepTex } from './tex.js';
import type { VenueContext } from './types.js';

const LOREM = /\blorem\s+ipsum\b/i;
const LIPSUM = /\\lipsum(?![A-Za-z@])/;
const TODO_NOTE = /\\(?:todo|missingfigure)(?![A-Za-z@])/;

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

export function placeholderTextProblems(ctx: VenueContext): Problem[] {
  const files = ctx.texFiles ?? [];
  const out: Problem[] = [];
  for (const { re, what, fix } of KINDS) {
    for (const hit of grepTex(files, re)) {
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
