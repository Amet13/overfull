import type { Problem } from '../types.js';
import type { VenueProfile } from './types.js';

/** A profile is flagged when its `checkedOn` date is more than this many months old. */
export const STALE_AFTER_MONTHS = 14;

/** A profile is flagged this many days after its edition's submission deadline. */
export const DEADLINE_GRACE_DAYS = 30;

const DAY_MS = 86_400_000;

function utcDate(s: string | undefined): Date | undefined {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s ?? '');
  return m ? new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]))) : undefined;
}

/**
 * Days since the submission deadline of the profile's edition, when that is more than
 * `DEADLINE_GRACE_DAYS`: the profile describes a past edition. Undefined otherwise.
 */
export function daysPastEdition(profile: VenueProfile, now: Date): number | undefined {
  const deadline = utcDate(profile.deadline);
  if (!deadline) return undefined;
  const days = Math.floor((now.getTime() - deadline.getTime()) / DAY_MS);
  return days > DEADLINE_GRACE_DAYS ? days : undefined;
}

/**
 * A past edition's page limit may not be the next one's: `page-limit-exceeded` becomes a
 * warning that says so. Paper size, anonymity and style-file rules keep their severity.
 */
export function pastEditionLimits(
  profile: VenueProfile,
  now: Date,
  problems: Problem[],
): Problem[] {
  if (daysPastEdition(profile, now) === undefined) return problems;
  const edition =
    typeof profile.year === 'number' ? `the ${profile.year} edition` : 'a past edition';
  return problems.map((p) =>
    p.rule === 'page-limit-exceeded' && p.severity === 'error'
      ? {
          ...p,
          severity: 'warning',
          message: `${p.message}. That is the limit of ${edition}, whose deadline (${profile.deadline}) has passed: check the current call for papers`,
        }
      : p,
  );
}

/**
 * Info note when the venue profile is for an edition whose submission deadline passed more
 * than 30 days ago, or else when it was last compared with the official pages long ago.
 */
export function staleProfileProblems(profile: VenueProfile, now: Date): Problem[] {
  const sources = profile.source?.length ? ` (${profile.source.join(', ')})` : '';
  const days = daysPastEdition(profile, now);
  if (days !== undefined) {
    return [
      {
        rule: 'venue-profile-stale',
        check: 'venue',
        severity: 'info',
        message: `Profile ${profile.id} is for an edition whose submission deadline (${profile.deadline}) passed ${days} days ago; a later edition may have other rules`,
        fix: `For a camera-ready version, follow the venue's final instructions. For a later edition, read its call for papers${sources} and use its profile when there is one`,
        data: { profile: profile.id, deadline: profile.deadline, days },
      },
    ];
  }
  const checked = utcDate(profile.checkedOn);
  if (!checked) return [];
  const limit = new Date(checked);
  limit.setUTCMonth(limit.getUTCMonth() + STALE_AFTER_MONTHS);
  if (now.getTime() <= limit.getTime()) return [];
  return [
    {
      rule: 'venue-profile-stale',
      check: 'venue',
      severity: 'info',
      message: `Profile ${profile.id} was last checked against the venue's pages on ${profile.checkedOn}; it may be out of date`,
      fix: `Read the venue's current instructions${sources} before you submit`,
      data: { profile: profile.id, checkedOn: profile.checkedOn, months: STALE_AFTER_MONTHS },
    },
  ];
}
