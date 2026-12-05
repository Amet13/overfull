#!/usr/bin/env node
// The HALLMARK table on the accuracy page sits between two markers.
//
//   node bench/hallmark/docs.mjs [results.json]   # rewrite it from a complete run
//
// test/score.test.ts holds the page to bench/hallmark/results.json.
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { toMarkdown } from './score.mjs';

export const START = '<!-- hallmark:start (written by bench/hallmark/docs.mjs) -->';
export const END = '<!-- hallmark:end -->';

/** The text between the markers, or null when the page has none. */
export function docsBlock(text) {
  const a = text.indexOf(START);
  const b = text.indexOf(END);
  if (a < 0 || b < a) return null;
  return text.slice(a + START.length, b).trim();
}

export function writeDocs(file, table) {
  const text = readFileSync(file, 'utf8');
  const a = text.indexOf(START);
  const b = text.indexOf(END);
  if (a < 0 || b < a) throw new Error(`${file} has no ${START} … ${END} block`);
  writeFileSync(file, `${text.slice(0, a + START.length)}\n\n${table.trim()}\n\n${text.slice(b)}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const here = dirname(fileURLToPath(import.meta.url));
  const results = JSON.parse(readFileSync(process.argv[2] ?? join(here, 'results.json'), 'utf8'));
  if (results.partial) {
    console.error('bench/hallmark/docs.mjs: a partial run is not published');
    process.exit(1);
  }
  writeDocs(join(here, '..', '..', 'docs', 'guide', 'accuracy.md'), toMarkdown(results));
}
