import type { Problem } from '../types.js';
import { type CheckResult, statusOf } from '../types.js';
import { anonymityProblems } from './anonymity.js';
import { arxivProblems } from './arxiv.js';
import { disclosureProblems } from './disclosure.js';
import { draftLeftoverProblems } from './draft-leftovers.js';
import { layoutProblems } from './layout.js';
import { leftoverColorProblems } from './leftover-color.js';
import { anonymityLinkProblems } from './links.js';
import { marginProblems } from './margins.js';
import { pageLimitProblems, pageLimitText, paperSizeProblems } from './pages.js';
import { placeholderTextProblems } from './placeholder-text.js';
import {
  checklistProblems,
  hasRequiredSections,
  requiredSectionProblems,
} from './required-sections.js';
import { reviewRecordProblems } from './review-records.js';
import { pastEditionLimits, staleProfileProblems } from './stale.js';
import { styleFileProblems } from './style-file.js';
import type { VenueContext, VenueProfile } from './types.js';

/**
 * True when the profile sets something a venue rule checks: a page limit, a paper size,
 * anonymity, a disclosure, arXiv rules, style files or a text block. Generic and Thesis set
 * none, so their venue check has nothing to pass: it is reported as not checked unless
 * a rule every profile runs (`review-records-in-source`, `placeholder-text`, `leftover-color`, `draft-leftovers`) found something.
 */
export function hasVenueRules(profile: VenueProfile): boolean {
  return Boolean(
    profile.pageLimit ||
      (profile.paper && profile.paper !== 'any') ||
      profile.anonymous ||
      (profile.disclosure && profile.disclosure !== 'off') ||
      profile.arxiv ||
      hasRequiredSections(profile) ||
      profile.styleFiles?.length ||
      profile.textBlock,
  );
}

/** Applies `venue.leftovers` (default: error for arXiv profiles, warning otherwise) to the leftover rules. */
function leftoverSeverity(profile: VenueProfile, problems: Problem[]): Problem[] {
  const mode = profile.leftovers ?? (profile.arxiv ? 'error' : 'warn');
  if (mode === 'off') return [];
  const severity = mode === 'error' ? 'error' : 'warning';
  return problems.map((p) => ({ ...p, severity }));
}

/** Runs the venue rules a profile enables. */
export function venueCheck(profile: VenueProfile, ctx: VenueContext): CheckResult {
  if (!ctx.facts && !ctx.texFiles?.length && !ctx.aux) {
    return {
      check: 'venue',
      status: 'skipped',
      problems: [],
      skippedReason: 'No PDF or .tex sources to check',
    };
  }
  const now = ctx.now ?? new Date();
  const problems = [
    ...pastEditionLimits(profile, now, pageLimitProblems(profile, ctx)),
    ...paperSizeProblems(profile, ctx),
    ...(profile.anonymous
      ? [...anonymityProblems(ctx, profile), ...anonymityLinkProblems(ctx)]
      : []),
    ...styleFileProblems(profile, ctx.texFiles ?? []),
    ...layoutProblems(profile, ctx),
    ...marginProblems(profile, ctx),
    ...disclosureProblems(profile.disclosure, ctx),
    ...requiredSectionProblems(profile.requiredSections, ctx),
    ...checklistProblems(profile.checklist, ctx),
    ...(profile.arxiv ? arxivProblems(ctx) : []),
    ...reviewRecordProblems(profile, ctx),
    ...leftoverSeverity(profile, [
      ...placeholderTextProblems(ctx, profile.leftoversAllow),
      ...leftoverColorProblems(ctx, profile.leftoversAllow),
      ...draftLeftoverProblems(profile, ctx),
    ]),
    ...staleProfileProblems(profile, now),
  ];
  const stats: Record<string, number> = {};
  if (ctx.facts) stats.pages = ctx.facts.pageCount;
  if (profile.pageLimit) stats.pageLimit = profile.pageLimit.max;
  if (!problems.length && !hasVenueRules(profile)) {
    return {
      check: 'venue',
      status: 'skipped',
      problems: [],
      skippedReason: `The ${profile.name} profile sets no page limit, paper size, anonymity, disclosure or style file to check: choose a venue profile`,
      stats,
    };
  }
  const errors = problems.filter((p) => p.severity === 'error').length;
  const warnings = problems.filter((p) => p.severity === 'warning').length;
  const parts = [`profile ${profile.id}`];
  const limitText = pageLimitText(profile, ctx);
  if (limitText) parts.push(limitText);
  else if (ctx.facts) parts.push(`${ctx.facts.pageCount} pages`);
  if (errors) parts.push(`${errors} to fix`);
  if (warnings) parts.push(`${warnings} to review`);
  return { check: 'venue', status: statusOf(problems), problems, summary: parts.join(', '), stats };
}
