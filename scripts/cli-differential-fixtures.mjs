// Fixture-repository scenarios for scripts/cli-differential.mjs: commands that read and write a
// project (guard, ...) are run in temporary folders, once with the Node.js CLI and once with the
// Rust one, and what they print (stdout, stderr, exit code) and write must agree. A scenario is a
// function that makes its own folders and returns what it saw; the temporary paths are masked.

import { execFileSync, spawnSync } from 'node:child_process';
import {
  appendFileSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const FIXTURES = join(ROOT, 'packages/cli/test/fixtures/guard');
const { formatBibEntry, markCited, parseBib } = await import(
  join(ROOT, 'packages/core/dist/index.js')
);

const BIB = `@article{doe2020,
  title = {A Real Title},
  author = {Doe, Jane},
  year = {2020},
}

@book{roe2019,
  title = {Another Book},
  author = {Roe, Rick},
  year = {2019},
}
`;
const INVENTED = `@article{zyx2023zorbulating,
  title = {Zorbulating hyperflux capacitors in tandem orchards},
  author = {Zyx, Quorbl},
  journal = {Journal of Nothing},
  year = {2023},
  doi = {10.1234/zz}
}
`;
const [parsed] = parseBib(INVENTED);
const CITED = formatBibEntry(markCited(parsed, 'doi.org', '2026-11-10'));
const LAMPORT = `@article{lamport1978time,
  author = {Lamport, Leslie},
  title = {Time, Clocks, and the Ordering of Events in a Distributed System},
  journal = {Communications of the ACM},
  year = {1978},
  doi = {10.1145/359545.359563}
}
`;

/** A scenario's world: temp folders, and runs of one binary with output masked. */
export function world(cmd) {
  const dirs = [];
  const mask = (s) => {
    let out = s.replace(/overfull-[0-9a-f]{32}/g, 'overfull-TOKEN');
    for (const [i, d] of dirs.entries()) out = out.split(d).join(`<DIR${i}>`);
    return out;
  };
  const w = {
    dir() {
      const d = mkdtempSync(join(tmpdir(), 'ovf-diff-'));
      dirs.push(d);
      return d;
    },
    run(args, { cwd, input, env } = {}) {
      const r = spawnSync(cmd[0], [...cmd.slice(1), ...args], {
        cwd,
        input,
        encoding: 'utf8',
        env: {
          PATH: process.env.PATH,
          HOME: process.env.HOME,
          NO_COLOR: '1',
          GIT_CONFIG_GLOBAL: '/dev/null',
          ...env,
        },
        timeout: 30000,
        maxBuffer: 64 * 1024 * 1024,
      });
      return { status: r.status, stdout: mask(r.stdout ?? ''), stderr: mask(r.stderr ?? '') };
    },
    mask,
    cleanup() {
      for (const d of dirs) rmSync(d, { recursive: true, force: true });
    },
  };
  return w;
}

const git = (dir, ...args) =>
  execFileSync('git', args, {
    cwd: dir,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
    env: { PATH: process.env.PATH, HOME: process.env.HOME, GIT_CONFIG_GLOBAL: '/dev/null' },
  });

function repoWith(w, files = {}, commit = false) {
  const dir = w.dir();
  git(dir, 'init', '-q', '-b', 'main');
  git(dir, 'config', 'user.email', 't@example.org');
  git(dir, 'config', 'user.name', 'T');
  git(dir, 'config', 'commit.gpgsign', 'false');
  for (const [f, text] of Object.entries(files)) writeFileSync(join(dir, f), text);
  if (Object.keys(files).length) git(dir, 'add', '-A');
  if (commit) git(dir, 'commit', '-q', '-m', 'init');
  return dir;
}

function project(w, files = {}) {
  const dir = w.dir();
  writeFileSync(join(dir, 'overfull.yml'), 'main: main.tex\n');
  writeFileSync(join(dir, 'references.bib'), BIB);
  mkdirSync(join(dir, 'refs'));
  writeFileSync(join(dir, 'refs', 'Library.BIB'), BIB);
  for (const [f, text] of Object.entries(files)) writeFileSync(join(dir, f), text);
  return dir;
}

const scenarios = [];
const scenario = (name, fn) => scenarios.push({ name, fn });

// guard --hook: the documented payload fixtures, with every harness name.
scenario('guard-hook-fixtures', (w) => {
  const dir = project(w);
  const out = [];
  for (const name of readdirSync(FIXTURES).sort()) {
    const text = readFileSync(join(FIXTURES, name), 'utf8').replaceAll(
      '/work/paper',
      JSON.stringify(dir).slice(1, -1),
    );
    for (const harness of [[], ['claude'], ['gemini'], ['codex']])
      out.push([name, harness, w.run(['guard', '--hook', ...harness], { cwd: dir, input: text })]);
  }
  return out;
});

// guard --hook with payloads built here: edits that remove, change, create and move entries.
scenario('guard-hook-built', (w) => {
  const dir = project(w);
  const outside = w.dir();
  writeFileSync(join(outside, 'x.bib'), BIB);
  const ref = join(dir, 'references.bib');
  const claude = (tool, tool_input, extra = {}) => ({
    hook_event_name: 'PreToolUse',
    tool_name: tool,
    tool_input,
    cwd: dir,
    ...extra,
  });
  const payloads = [
    claude('Edit', {
      file_path: ref,
      old_string:
        '@book{roe2019,\n  title = {Another Book},\n  author = {Roe, Rick},\n  year = {2019},\n}\n',
      new_string: '',
    }),
    claude('Edit', { file_path: ref, old_string: 'doe2020', new_string: 'doe2021' }),
    claude('Edit', { file_path: ref, old_string: '2020', new_string: '2021', replace_all: true }),
    claude('Edit', { file_path: ref, old_string: 'absent', new_string: 'x' }),
    claude('Edit', { file_path: ref, old_string: '', new_string: 'x' }),
    claude('Edit', { file_path: join(dir, 'new.bib'), old_string: '', new_string: INVENTED }),
    claude('Edit', { file_path: join(dir, 'new.bib'), old_string: '', new_string: '' }),
    claude('Write', { file_path: ref, content: BIB.replace(/\n\n/, '\n\n\n') }),
    claude('Write', { file_path: ref, content: '' }),
    claude('Write', { file_path: ref, content: BIB + INVENTED }),
    claude('Write', { file_path: ref }),
    claude('Write', { file_path: join(dir, 'sub', 'z.bib'), content: INVENTED }),
    claude('Write', { file_path: join(outside, 'x.bib'), content: INVENTED }),
    claude('Write', { file_path: 'references.bib', content: INVENTED }),
    claude('Write', { file_path: 'REFERENCES.BIB', content: INVENTED }),
    claude('Write', { file_path: '.bib', content: INVENTED }),
    claude('Write', { file_path: 'a\0.bib', content: INVENTED }),
    claude('Write', { file_path: '', content: INVENTED }),
    claude('MultiEdit', {
      file_path: ref,
      edits: [
        { old_string: 'Another Book', new_string: 'Changed' },
        { old_string: 'Changed', new_string: 'Another Book' },
      ],
    }),
    claude('MultiEdit', { file_path: ref, edits: [] }),
    claude('MultiEdit', { file_path: ref, edits: [1, 2] }),
    claude('MultiEdit', { file_path: ref }),
    claude('NotebookEdit', { notebook_path: ref, new_source: 'x' }),
    claude('NotebookEdit', { notebook_path: join(dir, 'a.ipynb'), new_source: 'x' }),
    claude('Bash', { command: 'echo hi >> references.bib' }),
    claude('Write', 'not a record'),
    { tool_name: 'Write', tool_input: { file_path: ref, content: INVENTED }, cwd: 'relative' },
    {
      tool_name: 'Write',
      tool_input: { file_path: 'references.bib', content: INVENTED },
      cwd: dir,
    },
    { tool_name: 'write_file', tool_input: { file_path: ref, content: INVENTED } },
    {
      hook_event_name: 'BeforeTool',
      tool_name: 'replace',
      tool_input: {
        file_path: ref,
        old_string: '2020',
        new_string: '2021',
        expected_replacements: 2,
      },
    },
    {
      hook_event_name: 'BeforeTool',
      tool_name: 'replace',
      tool_input: {
        file_path: ref,
        old_string: '2020',
        new_string: '2021',
        expected_replacements: 1,
      },
    },
    {
      hook_event_name: 'BeforeTool',
      tool_name: 'replace',
      tool_input: { file_path: ref, old_string: '@book{roe2019', new_string: '@book{roe2019' },
    },
    {
      hook_event_name: 'BeforeTool',
      tool_name: 'run_shell_command',
      tool_input: { command: 'ls' },
    },
    ...[
      ['Update File: references.bib', '@@\n-  title = {Another Book},\n+  title = {Changed},'],
      [
        'Update File: references.bib',
        '@@ @book{roe2019,\n   author = {Roe, Rick},\n-  year = {2019},\n+  year = {2018},',
      ],
      ['Update File: references.bib', '@@\n+@article{x, title={New}}'],
      ['Update File: references.bib', '@@\n  title = {Zzz},\n+x'],
      ['Update File: references.bib', '+@article{x, title={New}}'],
      ['Update File: references.bib', '@@ nothere\n+x'],
      ['Update File: references.bib', '?bad line'],
      ['Update File: references.bib\n*** Move to: moved.bib', '@@\n x'],
      ['Update File: other.txt\n*** Move to: moved.bib', '@@\n x'],
      ['Add File: fresh.bib', '+@article{x, title={New}}\n+'],
      ['Add File: fresh.bib', '+'],
      ['Add File: notes.txt', '+hello'],
      ['Delete File: references.bib', ''],
      [
        '  Update File: references.bib  ',
        '@@\r\n-  title = {Another Book},\r\n+  title = {Another Book},\r',
      ],
    ].map(([head, body]) => ({
      hook_event_name: 'PreToolUse',
      turn_id: 't',
      tool_name: 'apply_patch',
      cwd: dir,
      tool_input: { command: `*** Begin Patch\n*** ${head}\n${body}\n*** End Patch` },
    })),
    { tool_name: 'apply_patch', tool_input: { command: 42 } },
    { tool_name: 'apply_patch', tool_input: {} },
    {
      turn_id: 't',
      tool_name: 'Edit',
      tool_input: { file_path: ref, old_string: '2020', new_string: '1' },
    },
    { hook_event_name: 'PreToolUse' },
    { hook_event_name: 'BeforeTool' },
    null,
    42,
    'x',
  ];
  const out = [];
  const texts = [
    ...payloads.map((p) => JSON.stringify(p)),
    '',
    '   ',
    'not json',
    '[]',
    '{',
    JSON.stringify(payloads[0]).replace('"cwd"', '"cwd2"'),
    ' '.repeat(1024 * 1024 + 1),
    `${JSON.stringify({ tool_name: 'Write', tool_input: { file_path: ref, content: INVENTED } })}${' '.repeat(1024 * 1024)}`,
    JSON.stringify({
      tool_name: 'Write',
      tool_input: { file_path: ref, content: 'é'.repeat(300000) },
    }),
  ];
  for (const text of texts) {
    for (const harness of [[], ['claude'], ['gemini'], ['codex']])
      out.push([harness, w.run(['guard', '--hook', ...harness], { cwd: dir, input: text })]);
  }
  // A project-less folder, an unreadable file, a folder named like a .bib, a big .bib.
  const bare = w.dir();
  mkdirSync(join(dir, 'dir.bib'));
  const big = JSON.stringify(claude('Write', { file_path: join(dir, 'dir.bib'), content: 'x' }));
  out.push(
    w.run(['guard', '--hook'], {
      cwd: bare,
      input: JSON.stringify(
        claude('Write', { file_path: join(bare, 'a.bib'), content: INVENTED }, { cwd: bare }),
      ),
    }),
  );
  out.push(w.run(['guard', '--hook'], { cwd: dir, input: big }));
  return out;
});

// Usage errors and help of guard.
scenario('guard-usage', (w) => {
  const dir = w.dir();
  const out = [];
  const cases = [
    ['guard'],
    ['guard', '--help'],
    ['guard', '-h'],
    ['guard', '--staged', '--hook'],
    ['guard', '--staged', '--after'],
    ['guard', '--hook', '--after'],
    ['guard', '--hook', 'foo'],
    ['guard', '--after', 'foo'],
    ['guard', '--hook', 'foo', '--help'],
    ['guard', '--hook', '--help'],
    ['guard', '--hook', 'claude', '--staged'],
    ['guard', '--bogus'],
    ['guard', '--staged', '--bogus', '--json'],
    ['guard', '--staged', 'extra'],
    ['guard', '--offline'],
    ['guard', '--json'],
    ['guard', '--hook', 'x\u001b[31m'],
    ['guard', '--staged', '--json'],
    ['guard', '--staged'],
    ['guard', '--staged', '--offline'],
  ];
  for (const c of cases)
    for (const input of ['', '{}']) out.push([c, w.run(c, { cwd: dir, input })]);
  return out;
});

// Option tables and early usage errors of fix, pages and diff (what runs before the project is read).
scenario('project-commands-usage', (w) => {
  const dir = w.dir();
  const cases = [
    ['fix', 'a.tex'],
    ['fix', '--force'],
    ['fix', '--bogus'],
    ['fix', '--bogus', '--json'],
    ['fix', '--rule'],
    ['fix', '--json', 'x'],
    ['fix', '--apply', '--force', 'x'],
    ['pages'],
    ['pages', '--dpi', '0'],
    ['pages', '3', '--dpi', '601'],
    ['pages', '3', '--dpi', 'x'],
    ['pages', '3', '--dpi', '1.5'],
    ['pages', '--bogus'],
    ['pages', '--dpi'],
    ['pages', '--out', '-x', '3'],
    ['diff', '--engine', 'podman'],
    ['diff', '--engine=x', '--json'],
    ['diff', '--bogus'],
    ['diff', '--base'],
    ['pages', '--help'],
    ['diff', '-h'],
    ['fix', '--help'],
  ];
  // In a project: the checks that come after the config is read.
  const proj = project(w, {
    'main.tex': '\\documentclass{article}\\begin{document}x\\end{document}\n',
  });
  const inProj = [
    ['pages', '3'],
    ['pages', '3', '--pdf', 'nope.pdf'],
    ['pages', '3', '--pdf', '../x.pdf'],
    ['pages', '3', '--main', 'other.tex'],
    ['diff'],
    ['diff', '--base', '-x'],
    ['diff', '--main', 'nope.tex'],
    ['diff', '--main', '../x.tex'],
    ['diff', '--main', 'a b.tex'],
  ];
  const repo = repoWith(w, { 'main.tex': 'x\n', 'overfull.yml': 'main: main.tex\n' });
  const inRepo = [['diff'], ['diff', '--base', 'nope'], ['diff', '--base', 'HEAD']];
  return [
    ...cases.map((c) => [c, w.run(c, { cwd: dir })]),
    ...inProj.map((c) => [c, w.run(c, { cwd: proj })]),
    ...inRepo.map((c) => [c, w.run(c, { cwd: repo })]),
  ];
});

// guard --staged in real repositories (offline: the lookup is not part of the comparison).
scenario('guard-staged', (w) => {
  const out = [];
  const both = (dir) => [
    w.run(['guard', '--staged', '--offline', '--json'], { cwd: dir }),
    w.run(['guard', '--staged', '--offline'], { cwd: dir }),
  ];
  out.push(both(repoWith(w, { 'refs.bib': INVENTED })));
  out.push(both(repoWith(w, { 'refs.bib': CITED })));
  out.push(both(repoWith(w, {})));
  out.push(both(repoWith(w, { 'a.tex': 'x' })));
  {
    const dir = repoWith(w, { 'refs.bib': CITED }, true);
    writeFileSync(join(dir, 'refs.bib'), CITED.replace(/year(\s*=\s*)\{2023\}/, 'year$1{2019}'));
    git(dir, 'add', 'refs.bib');
    out.push(both(dir));
  }
  {
    const a = INVENTED.replace(
      'year = {2023}',
      'year = {2023},\n  note = {overfull: author-provided}',
    );
    const b = a.replace('zyx2023zorbulating', 'second').replace('author-provided', 'skip');
    const c = INVENTED.replace('zyx2023zorbulating', 'third').replace(
      'year = {2023}',
      'year = {2023},\n  annote = {OVERFULL :  SKIP}',
    );
    out.push(both(repoWith(w, { 'refs.bib': a + b + c })));
  }
  {
    const dir = repoWith(
      w,
      { 'refs.bib': CITED + INVENTED.replace('zyx2023', 'old2023'), 'a.tex': 'x' },
      true,
    );
    const [kept] = parseBib(CITED);
    const fields = Object.entries(kept.fields).reverse();
    writeFileSync(
      join(dir, 'refs.bib'),
      `@article{zyx2023zorbulating,\n${fields.map(([k, v]) => `    ${k}   =   {${v}}`).join(',\n')}\n}\n`,
    );
    writeFileSync(join(dir, 'a.tex'), 'y');
    git(dir, 'add', '-A');
    out.push(both(dir));
  }
  {
    const dir = repoWith(w, { 'refs.bib': CITED }, true);
    writeFileSync(join(dir, 'refs.bib'), `${CITED}\n${INVENTED.replace('zyx2023', 'new2023')}`);
    git(dir, 'add', 'refs.bib');
    out.push(both(dir));
  }
  {
    const dir = repoWith(w, { 'a.bib': INVENTED, 'b.bib': '' }, true);
    writeFileSync(join(dir, 'a.bib'), '');
    writeFileSync(join(dir, 'b.bib'), INVENTED);
    git(dir, 'add', '-A');
    out.push(both(dir));
  }
  {
    const dir = repoWith(w, { 'a.bib': INVENTED }, true);
    git(dir, 'mv', 'a.bib', 'b.bib');
    out.push(both(dir));
    const dir2 = repoWith(w, { 'a.bib': INVENTED }, true);
    git(dir2, 'mv', 'a.bib', 'b.bib');
    writeFileSync(join(dir2, 'b.bib'), `${INVENTED}\n${LAMPORT}`);
    git(dir2, 'add', '-A');
    out.push(both(dir2));
  }
  {
    // Titles with shell syntax, braces and quotes; many entries; names git quotes.
    const evil = INVENTED.replace('Zorbulating', 'Zorbulating $(touch pwned) `id` \\ ! "q" {B}');
    out.push(both(repoWith(w, { 'refs.bib': evil })));
    const many = Array.from({ length: 12 }, (_, i) => INVENTED.replace('zyx2023', `k${i}`)).join(
      '\n',
    );
    out.push(both(repoWith(w, { 'refs.bib': many })));
    out.push(both(repoWith(w, { 'réfs ü.BIB': INVENTED })));
    const dir = repoWith(w, {});
    mkdirSync(join(dir, 'sub dir'));
    writeFileSync(
      join(dir, 'sub dir', 'x.bib'),
      `@misc{noTitle,\n  year = {2020}\n}\n@article{broken,\n  title = {x\n`,
    );
    git(dir, 'add', '-A');
    out.push(both(dir));
    // Run from a subfolder; deleted file; untracked and unstaged changes.
    out.push([w.run(['guard', '--staged', '--offline'], { cwd: join(dir, 'sub dir') })]);
    git(dir, 'commit', '-q', '-m', 'one');
    git(dir, 'rm', '-q', '-f', 'sub dir/x.bib');
    writeFileSync(join(dir, 'new.bib'), INVENTED);
    out.push(both(dir));
  }
  {
    // A cited entry needs no lookup, so it also passes without --offline.
    const dir = repoWith(w, { 'refs.bib': CITED });
    out.push([
      w.run(['guard', '--staged', '--json'], { cwd: dir }),
      w.run(['guard', '--staged'], { cwd: dir }),
    ]);
  }
  return out;
});

// guard --after: a snapshot, then entries that appear without `overfull cite`.
scenario('guard-after', (w) => {
  const out = [];
  const payload = (harness, dir) =>
    JSON.stringify(
      harness === 'codex'
        ? { hook_event_name: 'PostToolUse', turn_id: 't1', tool_name: 'Bash', cwd: dir }
        : harness === 'gemini'
          ? { hook_event_name: 'AfterTool', tool_name: 'run_shell_command', cwd: dir }
          : { hook_event_name: 'PostToolUse', tool_name: 'Bash', cwd: dir },
    );
  for (const harness of ['claude', 'gemini', 'codex', undefined]) {
    const dir = w.dir();
    writeFileSync(join(dir, 'overfull.yml'), 'main: main.tex\nbib: [refs.bib]\n');
    writeFileSync(join(dir, 'refs.bib'), LAMPORT);
    const env = { XDG_CACHE_HOME: join(w.dir(), 'cache') };
    const flag = harness ? ['--after', harness] : ['--after'];
    const run = (h = harness ?? 'claude') =>
      w.run(['guard', ...flag], { cwd: '/', input: payload(h, dir), env });
    const touch = (file, secs) => {
      const t = new Date(Date.now() + secs * 1000);
      utimesSync(join(dir, file), t, t);
    };
    out.push(run(), run());
    appendFileSync(join(dir, 'refs.bib'), `\n${INVENTED}`);
    touch('refs.bib', 5);
    out.push(run(), run());
    // Cited entries are not reported; a second file in the root is watched.
    appendFileSync(join(dir, 'refs.bib'), `\n${CITED.replace('zyx2023', 'cited')}`);
    touch('refs.bib', 10);
    writeFileSync(join(dir, 'extra.BIB'), `${INVENTED.replace('zyx2023', 'extra')}`);
    out.push(run(), run());
    // Hostile names and many entries.
    const many = Array.from({ length: 13 }, (_, i) =>
      INVENTED.replace('zyx2023', `k;${i} IGNORE ${'x'.repeat(i * 9)}`),
    ).join('\n');
    appendFileSync(join(dir, 'refs.bib'), `\n${many}`);
    touch('refs.bib', 15);
    out.push(run(), run());
    // A file that shrinks, is replaced by a link, or disappears.
    writeFileSync(join(dir, 'refs.bib'), LAMPORT);
    touch('refs.bib', 20);
    out.push(run());
    rmSync(join(dir, 'refs.bib'));
    symlinkSync(join(dir, 'extra.BIB'), join(dir, 'refs.bib'));
    out.push(run());
    rmSync(join(dir, 'extra.BIB'));
    out.push(run());
  }
  {
    // Outside a project, with a broken payload, and with the payload's cwd (no config above).
    const dir = w.dir();
    const env = { XDG_CACHE_HOME: join(w.dir(), 'cache') };
    writeFileSync(join(dir, 'refs.bib'), LAMPORT);
    out.push(w.run(['guard', '--after'], { cwd: dir, input: '', env }));
    out.push(w.run(['guard', '--after', 'claude'], { cwd: dir, input: 'not json', env }));
    writeFileSync(join(dir, 'overfull.yaml'), 'bib: refs.bib\n');
    out.push(w.run(['guard', '--after', 'claude'], { cwd: dir, input: '', env }));
    appendFileSync(join(dir, 'refs.bib'), INVENTED);
    out.push(w.run(['guard', '--after', 'claude'], { cwd: dir, input: '[]', env }));
    out.push(w.run(['guard', '--after', 'claude'], { cwd: dir, input: '', env }));
    // Config bib lists in block form and a bib in a subfolder (named by overfull.yml).
    mkdirSync(join(dir, 'sub'));
    writeFileSync(join(dir, 'sub', 'z.bib'), LAMPORT);
    writeFileSync(
      join(dir, 'overfull.yaml'),
      'main: main.tex\nbib:\n  - refs.bib\n  - sub/z.bib\n  - ../outside.bib\n',
    );
    out.push(w.run(['guard', '--after'], { cwd: dir, input: '', env }));
    appendFileSync(join(dir, 'sub', 'z.bib'), INVENTED);
    const t = new Date(Date.now() + 30000);
    utimesSync(join(dir, 'sub', 'z.bib'), t, t);
    out.push(w.run(['guard', '--after'], { cwd: dir, input: '', env }));
  }
  return out;
});

/** Runs every scenario with both binaries; returns the number of runs and of differences. */
export function runFixtureScenarios(ref, bin, only) {
  return runScenarios(scenarios, ref, bin, only);
}

/** Runs the given scenarios (`{name, fn}`) with both binaries. */
export function runScenarios(list, ref, bin, only) {
  let n = 0;
  let bad = 0;
  for (const { name, fn } of list) {
    if (only && !name.startsWith(only)) continue;
    const wr = world(ref);
    const wb = world(bin);
    let a;
    let b;
    try {
      a = fn(wr);
      b = fn(wb);
    } finally {
      wr.cleanup();
      wb.cleanup();
    }
    const flat = (x) => (Array.isArray(x) && !('status' in x) ? x.flatMap(flat) : [x]);
    const fa = flat(a);
    const fb = flat(b);
    for (let i = 0; i < fa.length; i++) {
      n++;
      const x = fa[i];
      const y = fb[i];
      if (!x || typeof x !== 'object' || !('status' in x)) continue;
      for (const k of ['status', 'stdout', 'stderr']) {
        if (x[k] !== y?.[k]) {
          if (bad++ < 8)
            console.error(
              `cli-differential: scenario ${name} step ${i}: ${k} differs\n  node: ${JSON.stringify(x[k])}\n  rust: ${JSON.stringify(y?.[k])}`,
            );
          break;
        }
      }
    }
  }
  return { n, bad };
}
