/**
 * The source locator for PDF findings, from proofback's Node package (an optional
 * dependency: the GitHub release file `proofback-node.tgz`, pinned in package.json).
 * It is loaded only when a check produced a page-only problem, and a missing package
 * is not an error: the report then stays as it was, with one info note.
 */
import type { LocateQuery, LocateResult, Locator } from '@overfull/core';

interface ProofbackModule {
  load(): Promise<string>;
  locate(
    pdf: Uint8Array,
    opts: { synctex?: Uint8Array; sources: Record<string, string>; queries: LocateQuery[] },
  ): LocateResult[];
}

/** The module name in a variable, so bundlers (the Action, the single file) leave it out. */
const PACKAGE = 'proofback';

/** proofback, or undefined when it is not installed or does not start. */
export async function loadProofback(): Promise<ProofbackModule | undefined> {
  try {
    const mod = (await import(PACKAGE)) as ProofbackModule & { default?: ProofbackModule };
    const pb = typeof mod.locate === 'function' ? mod : mod.default;
    if (!pb || typeof pb.locate !== 'function' || typeof pb.load !== 'function') return undefined;
    await pb.load();
    return pb;
  } catch {
    return undefined;
  }
}

/** A Locator over one PDF, its SyncTeX file and the project's .tex sources. */
export function proofbackLocator(
  pb: ProofbackModule,
  pdf: Uint8Array,
  synctex: Uint8Array,
  sources: Record<string, string>,
): Locator {
  return { locate: (queries) => pb.locate(pdf, { synctex, sources, queries }) };
}
