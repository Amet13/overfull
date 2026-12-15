/** The WebAssembly build loaded in this process (unit tests, Astro's build). Node only. */
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { ROOT } from '../lib/repo';
import * as wasm from '../wasm/overfull_wasm.js';

let ready = false;
export function run(fn: string, args: unknown[]): unknown {
  if (!ready) {
    wasm.initSync({
      module: readFileSync(path.join(ROOT, 'site/src/wasm/overfull_wasm_bg.wasm')),
    });
    ready = true;
  }
  const call = (wasm as unknown as Record<string, (...a: unknown[]) => unknown>)[fn];
  if (typeof call !== 'function') throw new Error(`no such function: ${fn}`);
  return call(...args);
}
