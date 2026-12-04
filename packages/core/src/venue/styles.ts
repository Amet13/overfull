import type { VenueProfileData } from './types.js';
import { venueProfileData } from './venues.generated.js';

/** Base name of a path, lower-cased. */
function baseName(file: string): string {
  return (file.split(/[\\/]/).pop() ?? file).toLowerCase();
}

/**
 * Venue profile ids whose data names `fileName` (a path or base name, case-insensitive) as a
 * required style file. Built from the profile data, so a new `venues/*.yml` is picked up
 * without code changes. Used to suggest a profile for a project that already contains a
 * venue's style file.
 */
export function profilesForStyleFile(
  fileName: string,
  profiles: Record<string, VenueProfileData> = venueProfileData,
): string[] {
  const want = baseName(fileName);
  return Object.values(profiles)
    .filter((p) => p.styleFiles?.some((f) => baseName(f.name) === want))
    .map((p) => p.id)
    .sort();
}

/** Classes of long documents: with `\chapter`, a thesis rather than a paper. */
const THESIS_CLASSES = new Set(['report', 'book', 'memoir', 'scrreprt', 'scrbook']);

/**
 * The class `\documentclass` loads in `source` (comments removed), or null. The option and
 * name parts cannot contain their own opening bracket, so a run of `\documentclass[` is
 * read in linear time.
 */
export function documentClassName(source: string): string | null {
  return /\\documentclass(?:\[[^[\]]*\])?\{([^{}]+)\}/.exec(source)?.[1]?.trim() ?? null;
}

/** The venue profile a project points to, and why. */
export interface VenueGuess {
  /** A venue's profile id, `thesis` or `generic`. */
  profile: string;
  /** How it was chosen, in words. */
  how: string;
  /** The project's style and class files that belong to a venue. */
  styleFiles: string[];
}

/**
 * The venue profile a project points to: the venue whose style or class file the project
 * has or loads, `thesis` for a report-like class with chapters, else `generic`. `sources`
 * is the `.tex` text with comments removed, `fileNames` the project's paths (its `.sty`,
 * `.cls` and `.bst` files count) and `documentClass` the main file's class. Used by
 * `overfull init --here`, by `overfull check` without overfull.yml, and by the browser check.
 */
export function guessVenue(
  input: { sources: string; fileNames?: readonly string[]; documentClass?: string | null },
  lookup: (fileName: string) => string[] = profilesForStyleFile,
): VenueGuess {
  const { sources, documentClass } = input;
  const names = new Set<string>();
  for (const f of input.fileNames ?? []) if (/\.(sty|cls|bst)$/i.test(f)) names.add(f);
  for (const m of sources.matchAll(/\\(?:usepackage|RequirePackage)(?:\[[^[\]]*\])?\{([^{}]+)\}/g))
    for (const p of (m[1] as string).split(',')) names.add(`${p.trim()}.sty`);
  if (documentClass) names.add(`${documentClass}.cls`);
  const styleFiles = [...names].sort().filter((n) => lookup(n).length > 0);
  const profiles = [...new Set(styleFiles.flatMap((n) => lookup(n)))].sort();
  const result = (profile: string, how: string) => ({ profile, how, styleFiles });
  if (profiles.length === 1) {
    const only = profiles[0] as string;
    return result(only, `the project uses a style file of the "${only}" venue`);
  }
  if (profiles.length > 1)
    return result(
      'generic',
      `style files match several venues (${profiles.join(', ')}): choose one`,
    );
  const looksLikeThesis =
    documentClass &&
    ((THESIS_CLASSES.has(documentClass) && /\\chapter\b/.test(sources)) ||
      /thesis|dissertation/i.test(documentClass));
  if (looksLikeThesis)
    return result(
      'thesis',
      `no known venue style file; class "${documentClass}" with chapters looks like a thesis`,
    );
  return result('generic', 'no known venue style file found, so no venue rules are assumed');
}
