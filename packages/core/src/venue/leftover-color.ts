/**
 * `leftover-color`: colored or highlighted change text left in the sources of a paper about
 * to be submitted: `\textcolor{red}{…}` / `{\color{blue} …}` with a plain primary color name,
 * `soul` markup (`\hl`, `\st`) and `changes` markup (`\added`, `\deleted`, `\replaced`,
 * `\highlight`, `\comment`). Comments are ignored. Every profile runs it, as a warning:
 * nothing is rewritten and no text of the paper is printed.
 */
import type { Problem } from '../types.js';
import { dropAllowed } from './leftover-allow.js';
import { grepTex } from './tex.js';
import type { VenueContext } from './types.js';

const COLORS = 'red|blue|green|cyan|magenta|orange|purple|violet|brown|pink|yellow';
const COLOR_TEXT = new RegExp(
  `\\\\(?:textcolor|color)\\s*(?:\\[[^\\]]*\\])?\\s*\\{(?:${COLORS})\\}`,
);
const SOUL = /\\(?:hl|st|sout)(?![A-Za-z@])/;
const CHANGES =
  /\\(?:added|deleted|replaced|highlight|comment)(?![A-Za-z@])\s*(?:\[[^\]]*\])?\s*\{/;

const KINDS: { re: RegExp; what: string; fix: string }[] = [
  {
    re: COLOR_TEXT,
    what: 'text in a plain primary color (`\\textcolor`/`\\color`)',
    fix: 'Remove the color markup, or define a named color if the color is meant to stay',
  },
  {
    re: SOUL,
    what: 'highlighted or struck-through text (`soul`)',
    fix: 'Accept the edit and remove the `\\hl`/`\\st` markup',
  },
  {
    re: CHANGES,
    what: 'tracked-change markup (`changes`)',
    fix: 'Accept or reject the change and remove the markup, or load `changes` with the `final` option',
  },
];

export function leftoverColorProblems(ctx: VenueContext, allow?: readonly string[]): Problem[] {
  const files = ctx.texFiles ?? [];
  const out: Problem[] = [];
  for (const { re, what, fix } of KINDS) {
    for (const hit of dropAllowed(grepTex(files, re, { skipLiteral: true }), allow)) {
      out.push({
        rule: 'leftover-color',
        check: 'venue',
        severity: 'warning',
        message: `${what} left in the sources`,
        location: { file: hit.file, line: hit.line },
        fix,
      });
    }
  }
  return out;
}
