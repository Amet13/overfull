/**
 * review-records-in-source: review records in a project prepared for submission. An
 * author who answers reviewers keeps the reviews in the project (`notes/reviews.md`,
 * `notes/response.md`, proofback's `.proofback/`, an answered PDF); uploaded with the
 * source to arXiv or a venue, they publish confidential reviews.
 *
 * The rule never prints reviewer text or names: only paths. Browser-safe: the caller
 * passes the file list and the text of `.proofback` round files (`VenueContext`).
 */
import type { Problem, Severity } from '../types.js';
import type { VenueContext, VenueProfile } from './types.js';

/** The most of one round file the rule reads; a larger file is not parsed. */
export const MAX_ROUND_BYTES = 2 * 1024 * 1024;

const NOTES = ['notes/reviews.md', 'notes/response.md'];

/** A proofback round file, whose text the caller passes in `VenueContext.reviewRounds`. */
export function isReviewRoundFile(path: string): boolean {
  return /^\.proofback\/rounds\/[^/]+\.json$/.test(path);
}

/** The paths to report, in a stable order: `.proofback/` once, then the files. */
export function reviewRecordPaths(files: string[]): string[] {
  const out: string[] = [];
  if (files.some((f) => f.startsWith('.proofback/'))) out.push('.proofback/');
  for (const n of NOTES) if (files.includes(n)) out.push(n);
  for (const f of files) if (/-answered\.pdf$/i.test(f)) out.push(f);
  return out;
}

/**
 * True when a round file names reviewers: proofback's `round.anonymized` is not true
 * (its default is false) and at least one item has an `author`. A file that is too big
 * or is not JSON names nobody we can see, so the rule stays a warning.
 */
export function roundNamesReviewers(text: string): boolean {
  if (text.length > MAX_ROUND_BYTES) return false;
  let doc: unknown;
  try {
    doc = JSON.parse(text);
  } catch {
    return false;
  }
  if (!doc || typeof doc !== 'object') return false;
  const { round, items } = doc as { round?: { anonymized?: unknown }; items?: unknown };
  if (round?.anonymized === true || !Array.isArray(items)) return false;
  return items.some(
    (i) =>
      i !== null &&
      typeof i === 'object' &&
      typeof (i as { author?: unknown }).author === 'string' &&
      (i as { author: string }).author.trim() !== '',
  );
}

export function reviewRecordProblems(profile: VenueProfile, ctx: VenueContext): Problem[] {
  if (profile.reviewRecords === 'ignore') return [];
  if (!profile.arxiv && !profile.anonymous) return [];
  const paths = reviewRecordPaths(ctx.files ?? []);
  if (!paths.length) return [];
  const named =
    profile.anonymous && (ctx.reviewRounds ?? []).some((r) => roundNamesReviewers(r.text));
  return paths.map((path) => {
    const severity: Severity = named && path === '.proofback/' ? 'error' : 'warning';
    const where = profile.arxiv
      ? 'Leave it out of the source you upload to arXiv'
      : 'Leave it out of the source you submit';
    return {
      rule: 'review-records-in-source',
      check: 'venue',
      severity,
      message: `${path} holds review records. ${where}`,
      location: { file: path },
      fix:
        severity === 'error'
          ? 'A round in `.proofback/` names its reviewers. Build the upload from a clean copy without `.proofback/`, or re-import with `proofback import --anonymize-authors`.'
          : 'Build the upload from a list of files that leaves this path out, or set `venue.reviewRecords: ignore` in overfull.yml if it is not a review record.',
      data: { path },
    };
  });
}
