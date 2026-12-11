import {
  closeSync,
  existsSync,
  fstatSync,
  lstatSync,
  openSync,
  readdirSync,
  readFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { inflateRawSync } from 'node:zlib';
import type { Problem, SupplementEntry } from '@overfull/core';

const MAX_ENTRIES = 20_000;
const MAX_TEXT_BYTES = 200_000;
const MAX_ZIP_BYTES = 2_000_000_000;
const TEXT_EXT =
  /\.(?:py|ipynb|md|markdown|txt|rst|cfg|ini|toml|ya?ml|json|sh|bash|r|jl|m|c|cc|cpp|h|hpp|cu|java|js|ts|rs|go|tex|bib|csv|tsv|html|xml|bat|ps1)$|(?:^|\/)(?:readme|license|makefile|dockerfile|requirements\.txt)[^/]*$/i;

export class SupplementError extends Error {}

const unreadable = (path: string, why: string): Problem => ({
  rule: 'supplement-unreadable',
  check: 'venue',
  severity: 'error',
  message: `Cannot open the supplement ${path}: ${why}`,
  fix: 'Check the path and re-create the zip.',
});

/** A regular file's bytes, read through one descriptor so the file cannot change between check and read. */
function readRegular(path: string, maxBytes: number): { size: number; data?: Buffer } | undefined {
  let fd: number | undefined;
  try {
    fd = openSync(path, 'r');
    const st = fstatSync(fd);
    if (!st.isFile()) return undefined;
    return st.size <= maxBytes ? { size: st.size, data: readFileSync(fd) } : { size: st.size };
  } catch {
    return undefined;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

function looksText(buf: Buffer): boolean {
  return !buf.subarray(0, 4096).includes(0);
}

function walk(root: string): SupplementEntry[] {
  const out: SupplementEntry[] = [];
  const visit = (dir: string, rel: string): void => {
    for (const name of readdirSync(dir)) {
      if (out.length >= MAX_ENTRIES) throw new SupplementError(`more than ${MAX_ENTRIES} files`);
      const full = join(dir, name);
      const path = rel ? `${rel}/${name}` : name;
      const st = lstatSync(full);
      if (st.isSymbolicLink()) continue;
      if (st.isDirectory()) {
        // A folder entry keeps `.git` and caches visible to the rules without reading inside them.
        if (['.git', '.hg', '.svn', 'node_modules', '.venv'].includes(name)) {
          out.push({ path: `${path}/`, size: 0 });
          continue;
        }
        visit(full, path);
      } else if (st.isFile()) {
        const file = readRegular(full, TEXT_EXT.test(path) ? MAX_TEXT_BYTES : -1);
        if (!file) continue;
        const entry: SupplementEntry = { path, size: file.size };
        if (file.data && looksText(file.data)) entry.text = file.data.toString('utf8');
        out.push(entry);
      }
    }
  };
  visit(root, '');
  return out;
}

/** Entries of a zip, from its central directory. Stored and deflated entries only. */
export function readZip(buf: Buffer): SupplementEntry[] {
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 22 - 65_535); i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) throw new SupplementError('not a zip file (no end-of-archive record)');
  const count = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  const out: SupplementEntry[] = [];
  for (let n = 0; n < count; n++) {
    if (p + 46 > buf.length || buf.readUInt32LE(p) !== 0x02014b50)
      throw new SupplementError('damaged zip (bad central directory)');
    const method = buf.readUInt16LE(p + 10);
    const csize = buf.readUInt32LE(p + 20);
    const size = buf.readUInt32LE(p + 24);
    const nlen = buf.readUInt16LE(p + 28);
    const xlen = buf.readUInt16LE(p + 30);
    const clen = buf.readUInt16LE(p + 32);
    const local = buf.readUInt32LE(p + 42);
    const path = buf.toString('utf8', p + 46, p + 46 + nlen).replace(/\\/g, '/');
    p += 46 + nlen + xlen + clen;
    if (out.length >= MAX_ENTRIES) throw new SupplementError(`more than ${MAX_ENTRIES} files`);
    const entry: SupplementEntry = { path, size };
    if (!path.endsWith('/') && size <= MAX_TEXT_BYTES && TEXT_EXT.test(path)) {
      try {
        const start = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
        const data = buf.subarray(start, start + csize);
        const raw = method === 0 ? data : method === 8 ? inflateRawSync(data) : undefined;
        if (raw && looksText(raw)) entry.text = raw.toString('utf8');
      } catch {
        // an entry that cannot be read is simply not scanned
      }
    }
    out.push(entry);
  }
  return out;
}

/** The entries of a supplement folder or zip, or the problem that stops it from being read. */
export function readSupplement(
  path: string,
): { entries: SupplementEntry[] } | { problem: Problem } {
  if (!existsSync(path)) return { problem: unreadable(path, 'no such file or folder') };
  try {
    const st = lstatSync(path);
    if (st.isDirectory()) return { entries: walk(path) };
    if (!st.isFile()) return { problem: unreadable(path, 'not a folder or a zip file') };
    if (st.size > MAX_ZIP_BYTES)
      return { problem: unreadable(path, 'zip file is too large to read') };
    const zip = readRegular(path, MAX_ZIP_BYTES);
    if (!zip) return { problem: unreadable(path, 'not a folder or a zip file') };
    if (!zip.data) return { problem: unreadable(path, 'zip file is too large to read') };
    return { entries: readZip(zip.data) };
  } catch (err) {
    return { problem: unreadable(path, err instanceof Error ? err.message : String(err)) };
  }
}
