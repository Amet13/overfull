#!/usr/bin/env node
// Prints a HALLMARK run's answers in HALLMARK's own prediction format (JSONL), so its
// tool scores them and compares them with the tools on its leaderboard:
//
//   node bench/hallmark/predictions.mjs [results.json] > predictions-dev_public.jsonl
//   hallmark evaluate --predictions predictions-dev_public.jsonl --split dev_public
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { toPredictions } from './score.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const results = JSON.parse(readFileSync(process.argv[2] ?? join(here, 'results.json'), 'utf8'));
process.stdout.write(toPredictions(results));
