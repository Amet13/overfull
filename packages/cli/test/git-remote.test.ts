/**
 * The anonymity-link rule compares links with the owner of the project's git remote. The
 * remote comes from the repository's config file, read as text: no git command runs.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { runCheck } from '../src/check.js';
import { gitRemoteOwners, gitUserNames, remoteOwner } from '../src/git-remote.js';
import { tempDir } from './helpers.js';

const CONFIG = `[core]
\trepositoryformatversion = 0
[remote "origin"]
\turl = git@github.com:JaneDoe/paper.git
\tfetch = +refs/heads/*:refs/remotes/origin/*
[remote "lab"]
\turl = https://gitlab.com/doe-lab/paper
\tpushurl = ssh://git@bitbucket.org/jd-mirror/paper.git
[remote "overleaf"]
\turl = https://git.overleaf.com/0123456789abcdef
[branch "main"]
\tremote = origin
`;

function repo(config = CONFIG): string {
  const dir = tempDir();
  mkdirSync(join(dir, '.git'));
  writeFileSync(join(dir, '.git', 'config'), config);
  return dir;
}

describe('remoteOwner', () => {
  it('reads scp-like and URL remotes', () => {
    expect(remoteOwner('git@github.com:jdoe/x.git')).toEqual({ host: 'github.com', owner: 'jdoe' });
    expect(remoteOwner('https://GitHub.com/jdoe/x')).toEqual({ host: 'github.com', owner: 'jdoe' });
    expect(remoteOwner('ssh://git@gitlab.com:2222/grp/x.git')).toEqual({
      host: 'gitlab.com',
      owner: 'grp',
    });
    expect(remoteOwner('/srv/git/x.git')).toBeUndefined();
    expect(remoteOwner('C:/repos/x')).toBeUndefined();
  });
});

describe('gitRemoteOwners', () => {
  it('lists the owners on GitHub, GitLab and Bitbucket, from every remote', () => {
    expect(gitRemoteOwners(repo())).toEqual(['JaneDoe', 'doe-lab', 'jd-mirror']);
  });

  it('finds the repository from a subfolder and follows a .git file', () => {
    const root = repo();
    const paper = join(root, 'paper');
    mkdirSync(paper);
    expect(gitRemoteOwners(paper)).toContain('JaneDoe');

    const linked = tempDir();
    writeFileSync(join(linked, '.git'), `gitdir: ${join(root, '.git')}\n`);
    expect(gitRemoteOwners(linked)).toContain('JaneDoe');
  });

  it('follows a worktree’s commondir', () => {
    const root = repo();
    const wt = join(root, '.git', 'worktrees', 'review');
    mkdirSync(wt, { recursive: true });
    writeFileSync(join(wt, 'commondir'), '../..\n');
    const checkout = tempDir();
    writeFileSync(join(checkout, '.git'), `gitdir: ${wt}\n`);
    expect(gitRemoteOwners(checkout)).toContain('JaneDoe');
  });

  it('is empty without a repository or a code-hosting remote', () => {
    expect(gitRemoteOwners(tempDir())).toEqual([]);
    expect(gitRemoteOwners(repo('[remote "o"]\n\turl = https://example.org/a/b\n'))).toEqual([]);
  });
});

describe('check: anonymity-link with a git remote', () => {
  it('reports only the remote owner’s link in a double-blind paper', async () => {
    const dir = repo();
    writeFileSync(join(dir, 'overfull.yml'), 'profile: double-blind\n');
    writeFileSync(
      join(dir, 'main.tex'),
      [
        '\\documentclass{article}',
        '\\author{Anonymous}',
        '\\begin{document}',
        'We use \\url{https://github.com/pytorch/pytorch} and',
        '\\url{https://github.com/huggingface/transformers}.',
        'Code: \\url{https://github.com/janedoe/paper-code}.',
        '\\end{document}',
        '',
      ].join('\n'),
    );
    const report = await runCheck({
      cwd: dir,
      offline: true,
      checks: ['venue'],
      env: { PATH: process.env.PATH },
    });
    const links = report.checks
      .flatMap((c) => c.problems)
      .filter((p) => p.rule === 'anonymity-link');
    expect(links.map((p) => p.data?.url)).toEqual(['https://github.com/janedoe/paper-code']);
  });
});

describe('gitUserNames', () => {
  it('reads user.name from the repository config', () => {
    const dir = repo(`${CONFIG}[user]\n\tname = Jane Doe\n\temail = jane@example.org\n`);
    expect(gitUserNames(dir)).toEqual(['Jane Doe']);
  });
  it('is empty without a name or a repository', () => {
    expect(gitUserNames(repo())).toEqual([]);
    expect(gitUserNames(tempDir())).toEqual([]);
  });
});
