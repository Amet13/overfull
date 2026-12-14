#!/usr/bin/env node
// Builds overfull-node.tgz: the npm/ launcher with the release binaries in vendor/.
//
//   node packaging/pack-npm.mjs --version 4.4.0 --out dist \
//     --bin linux-x64=assets/overfull-linux-x64 --bin win-x64=assets/overfull-win-x64.exe ...
//
// Not published to npm (docs/guide/install.md): the file is a release asset, checked by
// SHA256SUMS and the build provenance like the binaries. Needs `npm` on PATH.
import { execFileSync } from 'node:child_process';
import {
  chmodSync,
  copyFileSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

export const TARGETS = ['linux-x64', 'linux-arm64', 'darwin-x64', 'darwin-arm64', 'win-x64'];

/** `linux-x64=path` pairs → Map. Rejects unknown targets and repeats. */
export function parseBins(list) {
  const bins = new Map();
  for (const item of list) {
    const i = item.indexOf('=');
    const name = item.slice(0, i);
    if (i < 0 || !TARGETS.includes(name))
      throw new Error(`--bin wants <target>=<file>, target one of ${TARGETS.join(', ')}: ${item}`);
    if (bins.has(name)) throw new Error(`--bin ${name} given twice`);
    bins.set(name, item.slice(i + 1));
  }
  return bins;
}

/** The package.json of the tarball: the launcher's, at the release version. */
export function manifest(base, version) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`not a version: ${version}`);
  return `${JSON.stringify({ ...base, version }, null, 2)}\n`;
}

/** Stages the package in `dir` and returns nothing; the files are the ones `npm pack` takes. */
export function stage(root, dir, version, bins) {
  const src = join(root, 'npm');
  for (const d of ['bin', 'lib']) cpSync(join(src, d), join(dir, d), { recursive: true });
  copyFileSync(join(src, 'README.md'), join(dir, 'README.md'));
  writeFileSync(
    join(dir, 'package.json'),
    manifest(JSON.parse(readFileSync(join(src, 'package.json'), 'utf8')), version),
  );
  for (const [name, file] of bins) {
    const out = join(dir, 'vendor', name);
    mkdirSync(out, { recursive: true });
    const exe = join(out, name.startsWith('win') ? 'overfull.exe' : 'overfull');
    copyFileSync(file, exe);
    chmodSync(exe, 0o755);
  }
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const { values } = parseArgs({
    options: {
      version: { type: 'string' },
      out: { type: 'string' },
      bin: { type: 'string', multiple: true },
    },
  });
  if (!values.version || !values.out || !values.bin?.length) {
    console.error(
      'Usage: node packaging/pack-npm.mjs --version X.Y.Z --out dir --bin <target>=<file> ...',
    );
    process.exit(2);
  }
  const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
  const tmp = mkdtempSync(join(tmpdir(), 'overfull-npm-'));
  try {
    const pkg = join(tmp, 'package');
    mkdirSync(pkg);
    stage(root, pkg, values.version, parseBins(values.bin));
    // --ignore-scripts: the package has none, and nothing from it runs here.
    const name = execFileSync(
      'npm',
      ['pack', '--ignore-scripts', '--silent', '--pack-destination', tmp, pkg],
      { encoding: 'utf8' },
    )
      .trim()
      .split('\n')
      .pop();
    mkdirSync(values.out, { recursive: true });
    renameSync(join(tmp, name), join(values.out, 'overfull-node.tgz'));
    console.log(`wrote ${join(values.out, 'overfull-node.tgz')} for v${values.version}`);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}
