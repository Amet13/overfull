/**
 * `required-section-missing`, `checklist-missing`, `checklist-unfinished`: sections and
 * checklists a venue's author instructions require. Overfull checks that they exist and that
 * the template's unanswered markers are gone; it never judges what an answer says.
 */
import type { Problem } from '../types.js';
import { findCommands, grepTex } from './tex.js';
import type {
  ChecklistSpec,
  RequiredSection,
  TexFile,
  VenueContext,
  VenueProfile,
} from './types.js';

const HEADINGS = ['section', 'subsection', 'subsubsection', 'paragraph', 'chapter', 'addsec'];
/** Answer macros of the NeurIPS paper checklist (`\answerYes{}`, `\answerNA{}`, `\answerTODO{}`). */
const ANSWER_MACROS = /\\answer(?:Yes|No|NA|TODO)\b/;
/** Markers the NeurIPS template ships with: unanswered items and the instruction block. */
const UNFINISHED: { re: RegExp; what: string }[] = [
  { re: /\\answerTODO\b/, what: 'an unanswered item (`\\answerTODO`)' },
  { re: /\\justificationTODO\b/, what: 'an unfilled justification (`\\justificationTODO`)' },
  {
    re: /Delete this instruction block/i,
    what: 'the template instruction block ("Delete this instruction block")',
  },
];

/** Heading text with markup removed. */
function plain(arg: string): string {
  return arg
    .replace(/\\[a-zA-Z@]+\*?/g, ' ')
    .replace(/[{}~]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function compile(source: string): RegExp | null {
  try {
    return new RegExp(source, 'i');
  } catch {
    return null;
  }
}

function hasHeading(files: TexFile[], re: RegExp): boolean {
  return findCommands(files, HEADINGS).some((h) => re.test(plain(h.arg)));
}

function pdfHasHeading(ctx: VenueContext, re: RegExp): boolean {
  return Boolean(
    ctx.facts?.pages.some((p) =>
      p.text.split('\n').some((l) => l.length < 80 && re.test(l.replace(/^[\d.\s]+/, '').trim())),
    ),
  );
}

export function requiredSectionProblems(
  sections: RequiredSection[] | undefined,
  ctx: VenueContext,
): Problem[] {
  if (!sections?.length) return [];
  const files = ctx.texFiles ?? [];
  if (!files.length && !ctx.facts) return [];
  const out: Problem[] = [];
  for (const s of sections) {
    const re = compile(s.match);
    if (!re) continue;
    const found = files.length ? hasHeading(files, re) : pdfHasHeading(ctx, re);
    if (found) continue;
    const recommended = s.level === 'recommended';
    out.push({
      rule: 'required-section-missing',
      check: 'venue',
      severity: recommended ? 'warning' : 'error',
      message: `No "${s.title}" section found${recommended ? '' : ' (required by this venue)'}`,
      ...(s.note ? { detail: s.note } : {}),
      fix: `Add an unnumbered section such as \`\\section*{${s.title}}\`. The author writes it; Overfull only checks that it exists.`,
    });
  }
  return out;
}

export function checklistProblems(spec: ChecklistSpec | undefined, ctx: VenueContext): Problem[] {
  if (!spec) return [];
  const files = ctx.texFiles ?? [];
  if (!files.length && !ctx.facts) return [];
  const re = compile(spec.match) ?? /checklist/i;
  const present = files.length
    ? hasHeading(files, re) || grepTex(files, ANSWER_MACROS).length > 0
    : pdfHasHeading(ctx, re);
  if (!present) {
    return [
      {
        rule: 'checklist-missing',
        check: 'venue',
        severity: 'error',
        message: `No "${spec.title}" found (required by this venue)`,
        ...(spec.note ? { detail: spec.note } : {}),
        fix: `Add the venue's checklist from the official kit, under \`\\section*{${spec.title}}\`, after the references or appendix as the instructions say. Do not remove or reword its questions.`,
      },
    ];
  }
  if (!files.length) return [];
  const out: Problem[] = [];
  for (const { re: marker, what } of UNFINISHED) {
    const hit = grepTex(files, marker)[0];
    if (!hit) continue;
    out.push({
      rule: 'checklist-unfinished',
      check: 'venue',
      severity: 'error',
      message: `The ${spec.title} still contains ${what}`,
      location: { file: hit.file, line: hit.line },
      fix: 'Answer every question with the provided macros and write a justification; delete the template instruction block but keep the section heading. The authors decide the answers.',
    });
  }
  return out;
}

export function hasRequiredSections(profile: VenueProfile): boolean {
  return Boolean(profile.requiredSections?.length || profile.checklist);
}
