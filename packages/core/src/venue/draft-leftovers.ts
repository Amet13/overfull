/**
 * `draft-leftovers`: draft-mode markup left in the sources of a paper about to be submitted:
 * a draft watermark (`draftwatermark`, `\SetWatermarkText`) and, for arXiv, `lineno` line numbers (venues that ask for line
 * numbers in review use them on purpose, so other profiles are not told). Comments are
 * ignored. Every profile runs the watermark part, as a warning: nothing is rewritten.
 */
import type { Problem } from '../types.js';
import { dropAllowed } from './leftover-allow.js';
import { findCommands, grepTex } from './tex.js';
import type { VenueContext, VenueProfile } from './types.js';

const WATERMARK_PACKAGES = ['draftwatermark', 'watermark', 'wallpaper'];
const WATERMARK_COMMANDS =
  /\\(?:SetWatermark(?:Text|Scale|Color|AngleOffset)|DraftwatermarkText)(?![A-Za-z@])/;
const LINENO = /\\(?:linenumbers|modulolinenumbers|pagewiselinenumbers)(?![A-Za-z@])/;

function usesPackage(ctx: VenueContext, names: string[]): { file: string; line: number }[] {
  const files = ctx.texFiles ?? [];
  return findCommands(files, ['usepackage', 'RequirePackage'])
    .filter((u) =>
      u.arg
        .split(',')
        .map((n) => n.trim())
        .some((n) => names.includes(n)),
    )
    .map((u) => ({ file: u.file, line: u.line }));
}

export function draftLeftoverProblems(profile: VenueProfile, ctx: VenueContext): Problem[] {
  const files = ctx.texFiles ?? [];
  const allow = profile.leftoversAllow;
  const out: Problem[] = [];
  const add = (hit: { file: string; line: number }, message: string, fix: string) =>
    out.push({
      rule: 'draft-leftovers',
      check: 'venue',
      severity: 'warning',
      message,
      location: { file: hit.file, line: hit.line },
      fix,
    });
  const markWatermark = (hit: { file: string; line: number }) =>
    add(
      hit,
      'a draft watermark is set up in the sources',
      'Remove the watermark package and its `\\SetWatermark…` settings before submitting',
    );
  for (const hit of usesPackage(ctx, WATERMARK_PACKAGES)) markWatermark(hit);
  for (const hit of dropAllowed(grepTex(files, WATERMARK_COMMANDS), allow)) markWatermark(hit);
  if (profile.arxiv) {
    const lineno = [...usesPackage(ctx, ['lineno']), ...dropAllowed(grepTex(files, LINENO), allow)];
    for (const hit of lineno) {
      add(
        hit,
        'line numbers (`lineno`) are switched on in a version for arXiv',
        'Remove `\\usepackage{lineno}` and `\\linenumbers`, or load `lineno` only in review builds',
      );
    }
  }
  return out;
}
