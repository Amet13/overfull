import { closeSync, fstatSync, openSync, readFileSync, statSync } from 'node:fs';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { USER_HOSTS } from '@overfull/core';

const MAX_CONFIG_BYTES = 1_000_000;
const MAX_LEVELS = 40;

/**
 * A small regular file's text, or undefined (missing, a folder, too large). The size check
 * and the read go through one descriptor, so the file cannot be swapped in between.
 */
function readSmall(path: string): string | undefined {
  let fd: number | undefined;
  try {
    fd = openSync(path, 'r');
    const st = fstatSync(fd);
    if (!st.isFile() || st.size > MAX_CONFIG_BYTES) return undefined;
    return readFileSync(fd, 'utf8');
  } catch {
    return undefined;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

function isDirectory(path: string): boolean {
  try {
    return statSync(path).isDirectory();
  } catch {
    return false;
  }
}

/**
 * The `config` text of the git repository that holds `root`: `.git/config` in `root` or
 * the nearest folder above, following a `.git` file (`gitdir: …`) and a worktree's
 * `commondir`.
 */
function gitConfigText(root: string): string | undefined {
  let d = resolve(root);
  for (let level = 0; level < MAX_LEVELS; level++) {
    const dotGit = join(d, '.git');
    // A `.git` file (a worktree or a submodule) points to the repository's folder.
    const pointer = readSmall(dotGit);
    let gitDir: string | undefined;
    if (pointer !== undefined) {
      const target = /^gitdir:(.*)$/m.exec(pointer)?.[1]?.trim();
      if (!target) return undefined;
      gitDir = isAbsolute(target) ? target : resolve(d, target);
    } else if (isDirectory(dotGit)) {
      gitDir = dotGit;
    }
    if (gitDir) {
      const common = readSmall(join(gitDir, 'commondir'))?.trim();
      if (common) gitDir = isAbsolute(common) ? common : resolve(gitDir, common);
      return readSmall(join(gitDir, 'config'));
    }
    const parent = dirname(d);
    if (parent === d) return undefined;
    d = parent;
  }
  return undefined;
}

/** Host and owner of a remote URL: scp-like `git@host:owner/repo` or a URL. */
export function remoteOwner(url: string): { host: string; owner: string } | undefined {
  if (!url.includes('://')) {
    // One letter before the colon is a Windows drive (`C:/repos/x`), as git reads it.
    const scp = /^(?:[^@/\s]+@)?([^:/\s]{2,}):\/?([^/\s]+)\//.exec(url);
    return scp ? { host: (scp[1] as string).toLowerCase(), owner: scp[2] as string } : undefined;
  }
  try {
    const u = new URL(url);
    const owner = u.pathname.split('/').filter(Boolean)[0];
    return owner ? { host: u.hostname.toLowerCase(), owner } : undefined;
  } catch {
    return undefined;
  }
}

/**
 * Owners of the project's git remotes on GitHub, GitLab or Bitbucket, read from the
 * repository's config file. No git command runs: a repository's own config can make git
 * run programs (`core.fsmonitor`), and the project may not be the user's.
 */
export function gitRemoteOwners(root: string): string[] {
  const text = gitConfigText(root);
  if (!text) return [];
  const owners = new Set<string>();
  let inRemote = false;
  for (const line of text.split(/\r?\n/)) {
    const section = /^\s*\[([^\]]*)\]/.exec(line);
    if (section) {
      inRemote = /^remote\s+"/.test((section[1] as string).trim());
      continue;
    }
    const url = inRemote ? /^\s*(?:push)?url\s*=\s*"?([^"\s]+)"?\s*$/i.exec(line)?.[1] : undefined;
    const r = url ? remoteOwner(url) : undefined;
    if (r && USER_HOSTS.includes(r.host.replace(/^www\./, ''))) owners.add(r.owner);
  }
  return [...owners];
}

/** `user.name` values in the repository's own config file (no git command runs). */
export function gitUserNames(root: string): string[] {
  const text = gitConfigText(root);
  if (!text) return [];
  const names: string[] = [];
  let inUser = false;
  for (const line of text.split(/\r?\n/)) {
    const section = /^\s*\[([^\]]*)\]/.exec(line);
    if (section) {
      inUser = (section[1] as string).trim().toLowerCase() === 'user';
      continue;
    }
    const m = inUser ? /^\s*name\s*=\s*"?([^"\r\n]+?)"?\s*$/i.exec(line) : null;
    if (m?.[1] && !names.includes(m[1])) names.push(m[1]);
  }
  return names;
}
