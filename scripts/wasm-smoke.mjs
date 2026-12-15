// Runs the real WebAssembly build of crates/overfull-wasm in Node.js and compares the
// build and output checks of every corpus log with tests/golden/log.
//   cargo build -p overfull-wasm --target wasm32-unknown-unknown --release --locked
//   wasm-bindgen --target nodejs --out-dir <dir> target/wasm32-unknown-unknown/release/overfull_wasm.wasm
//   node scripts/wasm-smoke.mjs <dir>
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';

const dir = process.argv[2];
if (!dir) {
  console.error('usage: node scripts/wasm-smoke.mjs <wasm-bindgen output dir>');
  process.exit(2);
}
const wasm = createRequire(import.meta.url)(resolve(dir, 'overfull_wasm.js'));
const root = new URL('..', import.meta.url).pathname;
let n = 0;
for (const f of readdirSync(join(root, 'tests/golden/log'))) {
  const name = f.replace(/\.json$/, '');
  const golden = JSON.parse(readFileSync(join(root, 'tests/golden/log', f), 'utf8'));
  const log = readFileSync(join(root, 'corpus', name, 'main.log'), 'utf8');
  const json = wasm.checkLog(log, 'main.tex');
  const report = JSON.parse(json);
  assert.deepEqual(report.checks, [golden.build, golden.output], name);
  assert.equal(wasm.render(json, 'json'), json, name);
  n++;
}
assert.throws(() => wasm.render('{}', 'json'), /not an Overfull report/);
assert.throws(() => wasm.render('{}', 'pdf'), /./);
console.log(`wasm-smoke: ${n} corpus logs agree with the goldens (version ${wasm.version()})`);

const cases = JSON.parse(readFileSync(join(root, 'tests/golden/wasm/references.json'), 'utf8'));
for (const c of cases) {
  assert.deepEqual(JSON.parse(wasm.checkReferences(JSON.stringify(c.files))), c.expected, c.name);
}
assert.throws(() => wasm.checkReferences('nope'), /bad files/);
console.log(`wasm-smoke: ${cases.length} offline references cases agree with the TypeScript`);

const venue = JSON.parse(readFileSync(join(root, 'tests/golden/wasm/venue.json'), 'utf8'));
for (const c of venue) {
  assert.deepEqual(JSON.parse(wasm.checkVenue(JSON.stringify(c.input), c.now)), c.expected, c.name);
}
assert.throws(() => wasm.checkVenue('nope', 0), /bad venue input/);
console.log(`wasm-smoke: ${venue.length} venue cases agree with the TypeScript`);

const access = JSON.parse(readFileSync(join(root, 'tests/golden/wasm/accessibility.json'), 'utf8'));
for (const c of access) {
  assert.deepEqual(
    JSON.parse(wasm.checkAccessibility(JSON.stringify(c.input))),
    c.expected,
    c.name,
  );
}
assert.throws(() => wasm.checkAccessibility('nope'), /bad accessibility input/);
console.log(`wasm-smoke: ${access.length} accessibility cases agree with the TypeScript`);
