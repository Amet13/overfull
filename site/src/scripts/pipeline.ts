/**
 * The browser check without the page: files and options in, a report out. The checks
 * themselves run in the WebAssembly build of Overfull (crates/overfull-wasm), the same Rust
 * code as `overfull check`; this file reads the PDF, drives the reference lookups in chunks
 * (progress and the Stop button) and hands everything to `checkAll`.
 * check.ts gives it the files the user added and shows what it returns.
 */
import type { Report } from '../lib/types';
import { callWasm } from './overfull-client';

export type Kind = 'log' | 'bib' | 'aux' | 'pdf' | 'tex';

export interface Loaded {
  name: string;
  kind: Kind;
  text?: string;
  data?: Uint8Array;
}

/** The profile menu's first choice: the venue the uploaded sources point to. */
export const DETECT_PROFILE = 'auto';

/** A store of lookup answers kept between runs. */
export interface RefCache {
  get(key: string): unknown;
  set(key: string, value: unknown): void;
}

export interface BrowserCheckOptions {
  /** Venue profile id (the profile menu), or `auto` to detect it from the sources. */
  profile: string;
  /** "Verify references online". */
  online: boolean;
  /** The report's target line. */
  target: string;
  cache?: RefCache;
  signal?: AbortSignal;
  /** Progress text; `fraction` drives the progress bar (null hides it). */
  onProgress?: (message: string, fraction?: number | null) => void;
  /** Called with true when online lookups start and false when they end (the Stop button). */
  onLookups?: (running: boolean) => void;
  /** False once a newer run has started: this run stops and returns null. */
  isCurrent?: () => boolean;
  /** Every path of an unpacked project, and its proofback round files (review-records-in-source). */
  project?: { paths: string[]; reviewRounds: { path: string; text: string }[] };
  /** Called to stop a lookup that is waiting for the network (the worker is restarted). */
  stop?: () => void;
}

export interface BrowserCheckResult {
  report: Report;
  /** The profile the run used; `how` says how it was detected, when it was. */
  profile: { id: string; name: string; how?: string };
  /** Files with nothing in them; named in a note, not checked. */
  empty: Loaded[];
  /** Why the PDF could not be read, if it could not. */
  pdfError?: string;
}

/** Files with nothing to check in them. */
export function emptyFiles(files: Loaded[]): Loaded[] {
  return files.filter((f) => (f.kind === 'pdf' ? !f.data?.length : !(f.text ?? '').trim()));
}

/** Arguments of the lookup chunks: three entries at a time, from the sources a page can reach. */
const CHUNK = 3;
// arXiv and DBLP refuse cross-origin requests from web pages, so only the sources a browser can
// reach are asked.
const SOURCES = ['crossref', 'doi.org', 'openalex'];

/** Runs every check the browser can run on the given files. Null when superseded. */
export async function runBrowserCheck(
  files: Loaded[],
  opts: BrowserCheckOptions,
): Promise<BrowserCheckResult | null> {
  const say = opts.onProgress ?? (() => {});
  const current = opts.isCurrent ?? (() => true);
  const signal = opts.signal;
  const empty = emptyFiles(files);
  const usable = files.filter((f) => !empty.includes(f));
  const text = usable
    .filter((f) => f.kind !== 'pdf')
    .map((f) => ({ name: f.name, kind: f.kind, text: f.text ?? '' }));
  const pdf = usable.find((f) => f.kind === 'pdf');
  let facts: unknown;
  let pdfError: string | undefined;

  if (pdf) {
    say(`Reading ${pdf.name}…`);
    try {
      facts = JSON.parse(await callWasm<string>('pdfFacts', pdf.data ?? new Uint8Array()));
    } catch (err) {
      pdfError = `${pdf.name}: This file isn’t a readable PDF (${err instanceof Error ? err.message : String(err)}).`;
    }
    if (!current()) return null;
  }

  let refResults: unknown[] | undefined;
  let refTotal: number | undefined;
  const bibs = text.filter((f) => f.kind === 'bib');
  if (opts.online && bibs.length) {
    const forLookup = JSON.stringify(text.filter((f) => f.kind === 'bib' || f.kind === 'aux'));
    refTotal = await callWasm<number>('referencesToCheck', forLookup);
    if (refTotal > 0) {
      opts.onLookups?.(true);
      refResults = [];
      const store: Record<string, unknown> = {};
      try {
        for (let i = 0; i < refTotal; i += CHUNK) {
          if (signal?.aborted) break;
          say(`Looking up references: ${i} of ${refTotal} done…`, i / refTotal);
          const options = JSON.stringify({ sources: SOURCES, timeoutMs: 12000, cache: store });
          const lookup = callWasm<string>('verifyReferences', forLookup, i, CHUNK, options);
          const stopped = new Promise<never>((_, reject) =>
            signal?.addEventListener('abort', () => reject(new Error('stopped')), { once: true }),
          );
          let part: { results: unknown[]; cache: Record<string, unknown> };
          try {
            part = JSON.parse(await Promise.race([lookup, stopped])) as typeof part;
          } catch (err) {
            if (signal?.aborted) {
              opts.stop?.();
              break;
            }
            throw err;
          }
          if (!current()) return null;
          refResults.push(...part.results);
          Object.assign(store, part.cache);
          for (const [k, v] of Object.entries(part.cache)) opts.cache?.set(k, v);
        }
      } finally {
        opts.onLookups?.(false);
      }
    }
  }

  say('Checking…');
  const answer = JSON.parse(
    await callWasm<string>(
      'checkAll',
      JSON.stringify({
        profile: opts.profile,
        target: opts.target,
        files: text,
        emptyKinds: empty.map((f) => f.kind),
        ...(pdf && facts ? { pdfName: pdf.name, facts } : {}),
        ...(pdfError ? { pdfError } : {}),
        ...(opts.project ? { project: opts.project } : {}),
        ...(refResults ? { refResults, refTotal } : {}),
        nowMs: Date.now(),
      }),
    ),
  ) as { report: Report; profile: { id: string; name: string; how?: string } };
  if (!current()) return null;
  return {
    report: answer.report,
    profile: answer.profile,
    empty,
    ...(pdfError ? { pdfError } : {}),
  };
}
