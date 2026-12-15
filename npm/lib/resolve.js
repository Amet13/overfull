// Finds what the launcher runs. Pure functions, so the tests need no process.
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));

/** The folder name under vendor/ for this platform, e.g. `linux-x64`, `win-x64`. */
export function target(platform = process.platform, arch = process.arch) {
  const os = { linux: 'linux', darwin: 'darwin', win32: 'win' }[platform];
  const cpu = { x64: 'x64', arm64: 'arm64' }[arch];
  return os && cpu ? `${os}-${cpu}` : null;
}

/**
 * The native binary: `OVERFULL_RUST_BIN` when set, else the one the package carries for
 * this platform (`vendor/<target>/overfull[.exe]`, written by packaging/pack-npm.mjs).
 * Returns `{ path }` or `{ error }`.
 */
export function nativeBinary(env = process.env, platform = process.platform, arch = process.arch) {
  if (env.OVERFULL_RUST_BIN) return { path: env.OVERFULL_RUST_BIN };
  const t = target(platform, arch);
  if (!t) return { error: `no overfull binary for ${platform} on ${arch}` };
  const path = join(here, '..', 'vendor', t, platform === 'win32' ? 'overfull.exe' : 'overfull');
  if (!existsSync(path)) {
    return {
      error: `this package has no binary for ${t}. Install overfull from https://amet13.github.io/overfull/install.sh instead`,
    };
  }
  return { path };
}

/**
 * What to run: `{ command, args }` (args go before the user's), or `{ error }`.
 * `OVERFULL_ENGINE=node` runs the TypeScript build named by `OVERFULL_NODE_CLI`
 * (overfull.cjs or packages/cli/dist/bin.js) while it still exists; anything else runs
 * the native binary.
 */
export function plan(env = process.env, platform = process.platform, arch = process.arch) {
  const engine = env.OVERFULL_ENGINE || 'rust';
  if (engine === 'node') {
    if (!env.OVERFULL_NODE_CLI) {
      return {
        error: 'OVERFULL_ENGINE=node needs OVERFULL_NODE_CLI (path to overfull.cjs or bin.js)',
      };
    }
    return { command: process.execPath, args: [env.OVERFULL_NODE_CLI] };
  }
  if (engine !== 'rust') return { error: `OVERFULL_ENGINE must be rust or node, not "${engine}"` };
  const bin = nativeBinary(env, platform, arch);
  if (bin.error) return { error: bin.error };
  return { command: bin.path, args: [] };
}
