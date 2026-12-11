import type { PdfFacts } from '../pdf/types.js';
import type { CheckId } from '../types.js';

export type Level = 'required' | 'recommended' | 'off';

export interface VenueProfile {
  id: string;
  name: string;
  description: string;
  /**
   * Page limit; `endLabel` counts pages up to the page of `\label{endLabel}`.
   * `counts` and `excludes` describe in words what the venue counts (documentation only).
   */
  pageLimit?: { max: number; endLabel?: string; counts?: string; excludes?: string[] };
  paper?: 'a4' | 'letter' | 'any';
  anonymous?: boolean;
  disclosure?: Level;
  accessibility?: Level;
  arxiv?: boolean;
  /** Sections the venue's author instructions require (`required-section-missing`). */
  requiredSections?: RequiredSection[];
  /** A paper checklist the venue requires (`checklist-missing`, `checklist-unfinished`). */
  checklist?: ChecklistSpec;
  /** `ignore` turns off `review-records-in-source` (overfull.yml: `venue.reviewRecords`). */
  reviewRecords?: 'check' | 'ignore';
  /**
   * Macros (`\todo`) and words (`XXX`) kept on purpose: `placeholder-text`, `leftover-color`
   * and `draft-leftovers` do not report them (overfull.yml: `venue.leftoversAllow`).
   */
  leftoversAllow?: string[];
  /**
   * Severity of `placeholder-text`, `leftover-color` and `draft-leftovers`: `warn`, `error` or
   * `off`. Default: `error` for arXiv profiles, `warn` for the rest (overfull.yml: `venue.leftovers`).
   */
  leftovers?: 'warn' | 'error' | 'off';
  /** Thresholds and severity of `low-resolution-image` and `figure-text-too-small`. */
  figures?: FigureSettings;
  /** Checks this profile runs by default. */
  checks?: CheckId[];
  /** Venue year, or `rolling` for venues without a yearly call. Set by profiles from `venues/`. */
  year?: number | 'rolling';
  /** Official pages the rules were read from. Set by profiles from `venues/`. */
  source?: string[];
  /** Date (YYYY-MM-DD) the rules were last compared with the official pages. */
  checkedOn?: string;
  /**
   * Submission deadline (YYYY-MM-DD) of the edition the profile describes, when its sources
   * state one. Some 30 days after it, `venue-profile-stale` says the profile is for a past
   * edition.
   */
  deadline?: string;
  /** Style or class files the venue requires, with the SHA-256 of the official copy when known. */
  styleFiles?: StyleFile[];
  /**
   * The venue's text block, in mm, from the official style file. Text printed outside it
   * (with 2 mm of tolerance) is `text-outside-block`. Without `leftMm` the block is taken as
   * centred horizontally; without `topMm` (or `heightMm`) only the width is checked.
   */
  textBlock?: TextBlock;
  /**
   * The venue's class or style hides the author names itself in review mode, so names in
   * `\author` are expected there and `anonymity-author-named` is not reported.
   */
  anonymizedByClass?: AnonymizedByClass;
  /** Free-text notes shown in the docs. */
  notes?: string;
}

export interface FigureSettings {
  /** Effective resolution (pixels per inch) below which an image is reported. Default 150. */
  minDpi?: number;
  /** Text size in points below which figure text is reported. Default 5. */
  minTextPt?: number;
  /** `warn` (default), `error` or `off`. */
  severity?: 'warn' | 'error' | 'off';
}

export interface RequiredSection {
  /** Name shown in messages, e.g. `Limitations`. */
  title: string;
  /** Case-insensitive regular expression tested against the heading text (markup removed). */
  match: string;
  /** `recommended` reports a warning; the default is an error. */
  level?: 'required' | 'recommended';
  /** What the venue says about it, shown under the problem. */
  note?: string;
}

export interface ChecklistSpec {
  /** Name shown in messages, e.g. `NeurIPS Paper Checklist`. */
  title: string;
  /** Case-insensitive regular expression for the checklist heading. */
  match: string;
  note?: string;
}

/**
 * When a venue class or package prints "Anonymous" instead of the authors. Review mode is on
 * when `package` is loaded (`\documentclass` or `\usepackage`), with one of `withOptions`
 * if that list is given, with none of `unlessOptions`, and none of `unlessCommands` is used.
 */
export interface AnonymizedByClass {
  /** Class or package name without extension, e.g. `neurips_2026`. */
  package: string;
  /** Review mode needs one of these options (e.g. `review`). Without it, review is the default. */
  withOptions?: string[];
  /** Any of these options turns review mode off (e.g. `final`). */
  unlessOptions?: string[];
  /** Any of these commands in the source turns review mode off (e.g. `iclrfinalcopy`). */
  unlessCommands?: string[];
}

export interface TextBlock {
  widthMm: number;
  heightMm?: number;
  leftMm?: number;
  topMm?: number;
}

export interface StyleFile {
  /** File name as it appears in the project, e.g. `neurips_2027.sty`. */
  name: string;
  /** Lower-case hex SHA-256 of the official file, if known. */
  sha256?: string;
}

/**
 * A venue profile as stored in `venues.generated.ts`: the fields of `venues/<id>.yml`.
 * `extends` names a built-in profile (default `generic`) that supplies the other defaults.
 */
export type VenueProfileData = Partial<VenueProfile> & {
  id: string;
  name: string;
  extends?: string;
};

export type InlineProfile = Partial<VenueProfile> & { extends?: string };

export interface TexFile {
  /** Project-relative path, forward slashes. */
  path: string;
  content: string;
}

export interface VenueContext {
  facts?: PdfFacts;
  /** Concatenated .aux content (main aux plus included chapter aux files). */
  aux?: string;
  texFiles?: TexFile[];
  /** Build log text, used to detect the engine. */
  log?: string;
  /** Project-relative file list (for arXiv packaging checks). */
  files?: string[];
  /** Project-relative path of the main .tex file. */
  main?: string;
  /** The `.bbl` named like the main file, when the project has one (arXiv checks). */
  bbl?: { path: string; text: string };
  /** "Now" for the profile-age note; defaults to the current date. Injectable for tests. */
  now?: Date;
  /** Text of the proofback round files (`.proofback/rounds/*.json`), for review-records-in-source. */
  reviewRounds?: { path: string; text: string }[];
  /**
   * Users or organizations that own the project's git remotes on GitHub, GitLab or
   * Bitbucket (`jdoe` of `git@github.com:jdoe/paper.git`). A link to their pages is
   * `anonymity-link`; with owners or author names known, other people's links are not.
   */
  repoOwners?: string[];
  /** `user.name` values from the project's git config, for anonymity-git-identity. */
  gitUserNames?: string[];
  /** Bytes of the figure files (PNG, JPEG, PDF) in the project, for anonymity-image-metadata. */
  images?: { path: string; bytes: Uint8Array }[];
}
