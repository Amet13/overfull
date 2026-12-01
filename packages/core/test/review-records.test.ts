/** review-records-in-source (issue 131): review records in a submission source. */
import { describe, expect, it } from 'vitest';
import {
  formatJson,
  formatSarif,
  getRule,
  isReviewRoundFile,
  type Problem,
  resolveProfile,
  venueCheck,
} from '../src/index.js';
import { reviewRecordPaths, roundNamesReviewers } from '../src/venue/review-records.js';

const tex = [
  { path: 'main.tex', content: '\\documentclass{article}\\begin{document}x\\end{document}' },
];
const SECRET = 'Reviewer 2 thinks section 3 is wrong';
const NAME = 'Prof. Jane Doe';
const round = (anonymized: boolean | undefined, author: string | null) =>
  JSON.stringify({
    schema_version: 1,
    round: { name: 'r1', ...(anonymized === undefined ? {} : { anonymized }) },
    items: [{ id: 'pb_1', author, untrusted_reviewer_text: SECRET }],
  });

function records(
  profileId: string,
  files: string[],
  rounds: { path: string; text: string }[] = [],
  inline = {},
) {
  const profile = { ...resolveProfile(profileId), ...inline };
  return venueCheck(profile, { texFiles: tex, files, reviewRounds: rounds }).problems.filter(
    (p) => p.rule === 'review-records-in-source',
  );
}

const ALL = [
  'main.tex',
  '.proofback/config.toml',
  '.proofback/rounds/r1.json',
  'notes/reviews.md',
  'notes/response.md',
  'notes/todo.md',
  'paper-answered.pdf',
  'figures/plot.pdf',
];

describe('review-records-in-source', () => {
  it('reports each path once, .proofback/ as one directory', () => {
    expect(reviewRecordPaths(ALL)).toEqual([
      '.proofback/',
      'notes/reviews.md',
      'notes/response.md',
      'paper-answered.pdf',
    ]);
    const p = records('arxiv', ALL);
    expect(p.map((x) => x.location?.file)).toEqual(reviewRecordPaths(ALL));
    expect(p.every((x) => x.severity === 'warning')).toBe(true);
    expect(p[0]?.message).toBe(
      '.proofback/ holds review records. Leave it out of the source you upload to arXiv',
    );
  });

  it('runs only under arxiv and anonymous profiles', () => {
    expect(records('generic', ALL)).toEqual([]);
    expect(records('aaai-2027', ALL)).toHaveLength(4);
    expect(records('arxiv', ['main.tex', 'notes/todo.md'])).toEqual([]);
  });

  it('under an anonymous profile, a round that names a reviewer makes .proofback/ an error', () => {
    const named = [{ path: '.proofback/rounds/r1.json', text: round(false, NAME) }];
    const p = records('aaai-2027', ALL, named);
    expect(p.find((x) => x.location?.file === '.proofback/')?.severity).toBe('error');
    expect(p.filter((x) => x.severity === 'error')).toHaveLength(1);
    // The same round under arxiv (not anonymous) stays a warning.
    expect(records('arxiv', ALL, named).every((x) => x.severity === 'warning')).toBe(true);
  });

  it('an anonymized round, a round without authors, or a malformed file stays a warning', () => {
    expect(roundNamesReviewers(round(true, NAME))).toBe(false);
    expect(roundNamesReviewers(round(false, null))).toBe(false);
    expect(roundNamesReviewers(round(false, '  '))).toBe(false);
    expect(roundNamesReviewers(round(undefined, NAME))).toBe(true); // proofback's default is false
    for (const text of ['{not json', 'null', '[]', '{"items": "x"}', 'x'.repeat(3 * 1024 * 1024)]) {
      expect(roundNamesReviewers(text)).toBe(false);
      const p = records('aaai-2027', ALL, [{ path: '.proofback/rounds/r1.json', text }]);
      expect(p.find((x) => x.location?.file === '.proofback/')?.severity).toBe('warning');
    }
  });

  it('venue.reviewRecords: ignore turns it off', () => {
    expect(records('arxiv', ALL, [], { reviewRecords: 'ignore' })).toEqual([]);
    expect(resolveProfile({ extends: 'arxiv', reviewRecords: 'ignore' }).reviewRecords).toBe(
      'ignore',
    );
  });

  it('the JSON report and SARIF carry the rule and the path, never reviewer text or names', () => {
    const named = [{ path: '.proofback/rounds/r1.json', text: round(false, NAME) }];
    const problems: Problem[] = records('aaai-2027', ALL, named);
    const report = {
      tool: 'overfull' as const,
      version: '0',
      status: 'fail' as const,
      checks: [{ check: 'venue' as const, status: 'fail' as const, problems }],
    };
    for (const out of [formatJson(report), formatSarif(report)]) {
      expect(out).toContain('review-records-in-source');
      expect(out).toContain('.proofback/');
      expect(out).not.toContain(SECRET);
      expect(out).not.toContain(NAME);
    }
  });

  it('is documented and knows the round files', () => {
    expect(getRule('review-records-in-source')?.check).toBe('venue');
    expect(isReviewRoundFile('.proofback/rounds/r1.json')).toBe(true);
    expect(isReviewRoundFile('.proofback/config.toml')).toBe(false);
    expect(isReviewRoundFile('x/.proofback/rounds/r1.json')).toBe(false);
  });
});
