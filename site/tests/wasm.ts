/**
 * Tests that run the WebAssembly build need `sh scripts/build-wasm.sh` first. Without the
 * build they are skipped, except where OVERFULL_REQUIRE_WASM=1 (the Linux CI job): there a
 * missing build is a failure.
 */
import { existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

export const hasWasm = existsSync(
  fileURLToPath(new URL('../src/wasm/overfull_wasm_bg.wasm', import.meta.url)),
);

describe('the WebAssembly build', () => {
  it.skipIf(!process.env.OVERFULL_REQUIRE_WASM)('is there (scripts/build-wasm.sh)', () => {
    expect(hasWasm).toBe(true);
  });
});
