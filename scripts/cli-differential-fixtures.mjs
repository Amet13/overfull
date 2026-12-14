// Fixture-repository scenarios for scripts/cli-differential.mjs: commands that read and write a
// project (guard, ...) are run in temporary folders, once with the Node.js CLI and once with the
// Rust one, and what they print (stdout, stderr, exit code) and write must agree. A scenario is a
// function that makes its own folders and returns what it saw; the temporary paths are masked.

import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  appendFileSync,
  chmodSync,
  closeSync,
  cpSync,
  fstatSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  rmSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32 } from 'node:zlib';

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
    for (const [i, d] of dirs.entries()) {
      out = out.split(d).join(`<DIR${i}>`);
      // A path relative to a sibling folder (../ovf-diff-xxx/p) holds only the base name.
      out = out.split(basename(d)).join(`<DIR${i}>`);
    }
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

/** A zip with stored (uncompressed) entries, for the supplement scenarios. */
function storedZip(files) {
  const parts = [];
  const central = [];
  let offset = 0;
  for (const [name, text] of Object.entries(files)) {
    const data = Buffer.from(text);
    const n = Buffer.from(name);
    const crc = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(n.length, 26);
    const head = Buffer.alloc(46);
    head.writeUInt32LE(0x02014b50, 0);
    head.writeUInt16LE(20, 4);
    head.writeUInt16LE(20, 6);
    head.writeUInt32LE(crc, 16);
    head.writeUInt32LE(data.length, 20);
    head.writeUInt32LE(data.length, 24);
    head.writeUInt16LE(n.length, 28);
    head.writeUInt32LE(offset, 42);
    central.push(head, n);
    parts.push(local, n, data);
    offset += 30 + n.length + data.length;
  }
  const dir = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(central.length / 2, 8);
  end.writeUInt16LE(central.length / 2, 10);
  end.writeUInt32LE(dir.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, dir, end]);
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

const listing = (dir) =>
  readdirSync(dir, { recursive: true })
    .filter((f) => !String(f).startsWith('.git'))
    .map(String)
    .sort();

// pages: real PDFs rendered with pdftoppm; the written files are compared by content.
scenario('pages', (w) => {
  const out = [];
  const pdf = readFileSync(join(ROOT, 'packages/core/test/fixtures/pdf/tagged.pdf'));
  const dir = w.dir();
  writeFileSync(join(dir, 'overfull.yml'), 'main: main.tex\n');
  writeFileSync(join(dir, 'main.tex'), 'x\n');
  writeFileSync(join(dir, 'main.pdf'), pdf);
  writeFileSync(join(dir, 'broken.pdf'), 'not a pdf');
  mkdirSync(join(dir, 'sub'));
  const seen = (c, cwd = dir) => {
    const r = w.run(c, { cwd });
    const files = listing(dir).filter((f) => f.endsWith('.png'));
    return [
      c,
      r,
      files,
      files.map((f) =>
        createHash('sha256')
          .update(readFileSync(join(dir, f)))
          .digest('hex'),
      ),
    ];
  };
  const cases = [
    ['pages', '1'],
    ['pages', '1', '--json'],
    ['pages', '1', '--dpi', '50', '--out', 'o'],
    ['pages', '1', '1', '--dpi', '30'],
    ['pages', '99'],
    ['pages', '1-'],
    ['pages', '0'],
    ['pages', 'x'],
    ['pages', '1', '--pdf', 'nope.pdf'],
    ['pages', '1', '--pdf', '../x.pdf'],
    ['pages', '1', '--out', '../x'],
    ['pages', '1', '--pdf', 'main.pdf', '--json'],
  ];
  for (const c of cases) out.push(seen(c));
  out.push(seen(['pages', '1', '--dpi', '40'], join(dir, 'sub')));
  out.push(seen(['pages', '1', '--pdf', 'main.pdf', '--out', 'p'], join(dir, 'sub')));
  const bare = w.dir();
  out.push(w.run(['pages', '1'], { cwd: bare }));
  return out;
});

// diff with stand-ins for latexdiff-vc and latexmk (neither is installed on CI).
scenario('diff', (w) => {
  const out = [];
  const bin = w.dir();
  const script = (name, body) => {
    writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`);
    chmodSync(join(bin, name), 0o755);
  };
  script(
    'latexdiff-vc',
    `[ "$FAKE_MODE" = ldfail ] && { echo "latexdiff error line" >&2; exit 2; }
[ "$FAKE_MODE" = ldfirst ] && case "$*" in *math-markup*) ;; *) echo first >&2; exit 2;; esac
while [ $# -gt 0 ]; do case "$1" in -r) sha=$2; shift;; --*) ;; *) main=$1;; esac; shift; done
stem=$(basename "$main" .tex); dir=$(dirname "$main")
echo x > "$dir/$stem-diff$sha.tex"`,
  );
  script(
    'latexmk',
    `for a in "$@"; do case "$a" in -outdir=*) o=\${a#-outdir=};; -jobname=*) j=\${a#-jobname=};; esac; done
mkdir -p "$o"
[ "$FAKE_MODE" = mkfail ] && { echo failed >&2; exit 12; }
echo pdf > "$o/$j.pdf"
[ "$FAKE_MODE" = mkerr ] && exit 12
exit 0`,
  );
  const env = (mode) => ({
    PATH: `${bin}:${process.env.PATH}`,
    OVERFULL_NO_DOCKER: '1',
    ...(mode ? { FAKE_MODE: mode } : {}),
  });
  const repo = () => {
    const dir = repoWith(w, { 'overfull.yml': 'main: main.tex\n', 'main.tex': 'one\n' });
    git(dir, 'commit', '-q', '-m', 'one');
    writeFileSync(join(dir, 'main.tex'), 'two\n');
    git(dir, 'commit', '-q', '-am', 'two');
    mkdirSync(join(dir, 'sub'));
    return dir;
  };
  const seen = (dir, c, mode, cwd = dir) => {
    const r = w.run(c, { cwd, env: env(mode) });
    // The short sha differs between the two repositories: mask it.
    const shas = ['HEAD~1', 'HEAD']
      .flatMap((r) => {
        try {
          return [git(dir, 'rev-parse', r).trim(), git(dir, 'rev-parse', '--short', r).trim()];
        } catch {
          return [];
        }
      })
      .sort((a, b) => b.length - a.length);
    const mask = (t) => shas.reduce((acc, x) => acc.split(x).join('<SHA>'), t);
    return [
      c,
      mode,
      { ...r, stdout: mask(r.stdout), stderr: mask(r.stderr) },
      listing(dir).map(mask),
    ];
  };
  for (const mode of [undefined, 'ldfail', 'ldfirst', 'mkfail', 'mkerr']) {
    for (const c of [
      ['diff'],
      ['diff', '--json'],
      ['diff', '--base', 'HEAD~1', '--out', 'sub/o.pdf'],
    ])
      out.push(seen(repo(), c, mode));
  }
  out.push(seen(repo(), ['diff', '--out', '../x.pdf']));
  out.push(seen(repo(), ['diff', '--base', 'nope']));
  out.push(seen(repo(), ['diff', '--base', '-x']));
  out.push(seen(repo(), ['diff', '--main', 'nope.tex']));
  out.push(seen(repo(), ['diff', '--engine', 'local']));
  {
    const dir = repo();
    out.push(seen(dir, ['diff'], undefined, join(dir, 'sub')));
    const d2 = repoWith(w, { 'overfull.yml': 'main: main.tex\n', 'main.tex': 'one\n' });
    out.push(seen(d2, ['diff']));
    git(d2, 'commit', '-q', '-m', 'one');
    out.push(seen(d2, ['diff']));
    writeFileSync(join(d2, 'main.tex'), 'changed\n');
    out.push(seen(d2, ['diff']));
    const nogit = project(w, { 'main.tex': 'x\n' });
    out.push([w.run(['diff'], { cwd: nogit, env: env() })]);
  }
  return out;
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

// check: every output flag, selection flag and error case, offline, on copies of corpus cases
// and on small hand-made projects.
scenario('check-flags', (w) => {
  const out = [];
  const env = { XDG_CACHE_HOME: join(w.dir(), 'cache'), OVERFULL_MAILTO: '' };
  const corpus = (id, extra = {}) => {
    const dir = w.dir();
    cpSync(join(ROOT, 'corpus', id), dir, { recursive: true });
    for (const [f, text] of Object.entries(extra)) {
      mkdirSync(dirname(join(dir, f)), { recursive: true });
      writeFileSync(join(dir, f), text);
    }
    return dir;
  };
  const run = (dir, args) => out.push(w.run(['check', '--offline', ...args], { cwd: dir, env }));
  const seen = (dir, file) => {
    let text = '(missing)';
    try {
      text = readFileSync(join(dir, file), 'utf8');
    } catch {}
    out.push({ status: 0, stdout: `${file}\n${text}`, stderr: '' });
  };
  const flags = [
    [],
    ['--json'],
    ['--markdown'],
    ['--annotations'],
    ['--sarif'],
    ['--html'],
    ['--gcc'],
    ['--verbose'],
    ['-v'],
    ['--fail-on', 'warning'],
    ['--fail-on', 'never'],
    ['--fail-on', 'bogus'],
    ['--fail-on'],
    ['--max-problems', '1'],
    ['--max-problems', '0'],
    ['--max-problems', 'x'],
    ['--max-problems', '1000000'],
    ['--rule', 'overfull-box'],
    ['--rule', 'overfull-box,undefined-reference', '--json'],
    ['--rule', 'overfull-bo'],
    ['--rule', 'nonexistent-rule-zzz'],
    ['--checks', 'build'],
    ['--checks', 'build,output', '--json'],
    ['--checks', 'references'],
    ['--checks', 'venue'],
    ['--checks', 'accessibility', '--json'],
    ['--checks', 'bogus'],
    ['--checks', ''],
    ['--profile', 'arxiv'],
    ['--profile', 'double-blind', '--json'],
    ['--profile', 'neurips-2026'],
    ['--profile', 'nonexistent-venue'],
    ['--json', '--sarif'],
    ['--json', '--markdown', '--html'],
    ['--watch', '--json'],
    ['--with-fixes'],
    ['--with-fixes', '--html'],
    ['--engine', 'bogus'],
    ['--engine', 'local', '--no-verapdf'],
    ['--bogus'],
    ['--mailto'],
    ['--mailto', 'me@example.org', '--json'],
    ['--refresh', '--json'],
    ['--project-cache', '--json'],
    ['main.tex'],
    ['main.tex', '--json'],
    ['other.tex', '--json'],
    ['main.tex', 'other.tex'],
    ['main.pdf', '--json'],
    ['main.log', '--json'],
    ['main.aux', '--json'],
    ['missing.log'],
    ['--log', 'missing.log'],
    ['--pdf', 'missing.pdf'],
    ['--aux', 'missing.aux'],
    ['--bib', 'missing.bib'],
    ['--bib', '../outside.bib'],
    ['--log', '../outside.log'],
    ['--main', 'nothere.tex', '--json'],
    ['notes.txt'],
    ['--config', 'missing.yml'],
    ['--supplement', 'nonexistent-dir', '--json'],
    ['--supplement', 'sup', '--json'],
    ['--supplement', 'sup', '--supplement-max-mb', '0'],
    ['--supplement', 'sup', '--supplement-max-mb', 'x'],
    [
      '--supplement',
      'sup',
      '--supplement-max-mb',
      '0.000001',
      '--supplement-author',
      'Jane Doe,Rick Roe',
    ],
    ['--supplement', 'sup.zip', '--json'],
    ['--write', 'json=out.json'],
    [
      '--write',
      'json=out.json',
      '--write',
      'markdown=out.md',
      '--write',
      'sarif=out.sarif',
      '--json',
    ],
    ['--write', 'html=report.html', '--markdown'],
    ['--write', 'gcc=out.gcc', '--write', 'annotations=out.ann'],
    ['--write', 'json'],
    ['--write', '=x'],
    ['--write', 'bogus=x'],
    ['--write', 'json=../out.json'],
  ];
  const cases = [
    ['overfull-hbox', {}],
    ['undefined-reference', {}],
    ['biblatex-undefined-citation', { 'refs.bib': BIB }],
    ['clean-document', { 'refs.bib': BIB, 'other.tex': '\\documentclass{article}\n' }],
  ];
  for (const [id, extra] of cases) {
    const dir = corpus(id, extra);
    writeFileSync(
      join(dir, 'sup.zip'),
      storedZip({
        'README.md': 'Jane Doe /home/jane/x\n',
        '.git/config': 'x',
        'a.py': 'print(1)\n',
      }),
    );
    mkdirSync(join(dir, 'sup'));
    writeFileSync(join(dir, 'sup', 'README.md'), 'Jane Doe wrote /home/jane/x\n');
    mkdirSync(join(dir, 'sup', '.git'));
    writeFileSync(join(dir, 'sup', 'a.py'), 'print(1)\n');
    for (const args of flags) {
      run(dir, args);
      for (const f of ['out.json', 'out.md', 'out.sarif', 'report.html', 'out.gcc', 'out.ann']) {
        if (args.some((a) => a.endsWith(`=${f}`))) seen(dir, f);
      }
    }
  }
  // Without overfull.yml: assumed main and venue; an empty folder; a style file for a venue.
  const empty = w.dir();
  run(empty, []);
  run(empty, ['--json']);
  run(empty, ['refs.bib']);
  const bibOnly = w.dir();
  writeFileSync(join(bibOnly, 'refs.bib'), BIB + INVENTED);
  run(bibOnly, ['refs.bib']);
  run(bibOnly, ['refs.bib', '--json']);
  run(bibOnly, ['refs.bib', '--offline', '--json']);
  run(bibOnly, ['--bib', 'refs.bib', '--checks', 'references', '--offline', '--sarif']);
  const venue = corpus('clean-document', { 'neurips_2026.sty': '% style\n' });
  run(venue, ['--json']);
  run(venue, ['--offline']);
  // Run from a subfolder of a project with overfull.yml.
  const proj = corpus('overfull-hbox', { 'overfull.yml': 'main: main.tex\n', 'sub/x.txt': 'x' });
  out.push(w.run(['check', '--offline'], { cwd: join(proj, 'sub'), env }));
  out.push(w.run(['check', '--offline', '../main.tex', '--json'], { cwd: join(proj, 'sub'), env }));
  // A broken overfull.yml and unknown keys.
  for (const yml of [
    'bogus: 1\n',
    'checks: bogus\n',
    'profile: nonexistent\n',
    'main: nothere.tex\n',
    'jobname: ../x\n',
  ]) {
    const d = corpus('overfull-hbox', { 'overfull.yml': yml });
    run(d, ['--offline']);
    run(d, ['--offline', '--json']);
  }
  return out;
});

// check with a built PDF: the PDF facts, accessibility, venue and page-only findings, with the
// PDFs of the test fixtures (no veraPDF, no network).
scenario('check-pdf', (w) => {
  const out = [];
  const env = { XDG_CACHE_HOME: join(w.dir(), 'cache') };
  const pdfs = [
    'packages/core/test/fixtures/pdf/noalt.pdf',
    'packages/core/test/fixtures/pdf/tagged.pdf',
    'packages/core/test/fixtures/pdf/untagged.pdf',
    'packages/cli/test/fixtures/locate/ref/main.pdf',
  ];
  // Not twocolumn.pdf (pdf_oxide measures the right edge of some text runs differently, so
  // text-outside-block differs) and not thesis.pdf: pdf_oxide joins "[?].Image" with a space where pdf.js does not, so the
  // evidence text differs (see pdf-extract-diff.mjs).
  const tex =
    '\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nHello \\includegraphics{x}\n\\end{document}\n';
  for (const pdf of pdfs) {
    for (const withLog of [false, true]) {
      const dir = w.dir();
      writeFileSync(join(dir, 'main.tex'), tex);
      cpSync(join(ROOT, pdf), join(dir, 'main.pdf'));
      if (withLog) cpSync(join(ROOT, 'corpus/clean-document/main.log'), join(dir, 'main.log'));
      for (const args of [
        [],
        ['--json'],
        ['--sarif'],
        ['--markdown'],
        ['--annotations'],
        ['--gcc'],
        ['--verbose'],
        ['--no-verapdf', '--json'],
        ['--engine', 'local', '--json'],
        ['--profile', 'arxiv', '--json'],
        ['--profile', 'double-blind', '--json'],
        ['--profile', 'neurips-2026', '--json'],
        ['--checks', 'output,accessibility,venue', '--json'],
        ['--pdf', 'main.pdf', '--json'],
        ['--synctex', 'main.synctex.gz', '--json'],
      ])
        out.push(w.run(['check', '--offline', ...args], { cwd: dir, env }));
    }
  }
  const bad = w.dir();
  writeFileSync(join(bad, 'main.tex'), tex);
  writeFileSync(join(bad, 'main.pdf'), 'not a pdf');
  out.push(w.run(['check', '--offline', '--json', '--checks', 'venue'], { cwd: bad, env }));
  const dirAsPdf = w.dir();
  writeFileSync(join(dirAsPdf, 'main.tex'), tex);
  mkdirSync(join(dirAsPdf, 'main.pdf'));
  out.push(w.run(['check', '--offline'], { cwd: dirAsPdf, env }));
  return out;
});

// fix reads the build log through the check pipeline: preview, JSON, HTML and --apply.
scenario('fix-check', (w) => {
  const out = [];
  for (const id of ['underscore-in-text', 'ampersand-in-text', 'overfull-hbox', 'clean-document']) {
    const dir = w.dir();
    cpSync(join(ROOT, 'corpus', id), dir, { recursive: true });
    for (const args of [[], ['--json'], ['--html'], ['--rule', 'x'], ['--apply', '--force'], []]) {
      out.push(w.run(['fix', ...args], { cwd: dir }));
    }
    out.push({ status: 0, stdout: readFileSync(join(dir, 'main.tex'), 'utf8'), stderr: '' });
  }
  const empty = w.dir();
  out.push(w.run(['fix'], { cwd: empty }));
  out.push(w.run(['fix', '--json'], { cwd: empty }));
  return out;
});

/** Runs every scenario with both binaries; returns the number of runs and of differences. */
/** Size, hash and executable bit of a file, read through one descriptor; undefined if unreadable. */
function fileLine(path) {
  let fd;
  try {
    fd = openSync(path, 'r');
    const st = fstatSync(fd);
    const hash = createHash('sha256').update(readFileSync(fd)).digest('hex').slice(0, 16);
    return `${st.size} ${hash}${st.mode & 0o111 ? ' x' : ''}`;
  } catch {
    return undefined;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

/** What a folder holds, as a comparable step: files with their hashes, links with their targets. */
function tree(dir) {
  const lines = [];
  const walk = (d, rel) => {
    const dirents = new Map(readdirSync(d, { withFileTypes: true }).map((e) => [e.name, e]));
    for (const name of [...dirents.keys()].sort()) {
      const full = join(d, name);
      const r = rel ? `${rel}/${name}` : name;
      if (name === '.git') {
        // The repository itself differs by commit time; only a pre-commit hook is compared.
        lines.push(`${r}/`);
        const hook = join(full, 'hooks', 'pre-commit');
        const h = fileLine(hook);
        if (h) lines.push(`${r}/hooks/pre-commit ${h}`);
        continue;
      }
      const entry = dirents.get(name);
      if (entry.isSymbolicLink()) lines.push(`${r} -> ${readlinkSync(full)}`);
      else if (entry.isDirectory()) {
        lines.push(`${r}/`);
        walk(full, r);
      } else if (/\.(fls|tar\.gz|tgz)$/.test(name)) lines.push(`${r} (varies)`);
      else lines.push(`${r} ${fileLine(full) ?? 'unreadable'}`);
    }
  };
  walk(dir, '');
  return { status: 0, stdout: `${lines.join('\n')}\n`, stderr: '' };
}

const GIT_USER = {
  GIT_CONFIG_COUNT: '2',
  GIT_CONFIG_KEY_0: 'user.name',
  GIT_CONFIG_VALUE_0: 'T',
  GIT_CONFIG_KEY_1: 'user.email',
  GIT_CONFIG_VALUE_1: 't@example.org',
};

const DOC = '\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n';

// init: a new project from a template, in many shapes of command line.
scenario('init-template', (w) => {
  const out = [];
  const step = (args, setup, env) => {
    const dir = w.dir();
    if (setup) setup(dir);
    out.push([args, w.run(args, { cwd: dir, env }), tree(dir)]);
  };
  for (const args of [
    ['init'],
    ['init', 'paper'],
    ['init', 'thesis', 'out'],
    ['init', 'paper', 'a/b/c'],
    ['init', 'my-thesis'],
    ['init', 'papr'],
    ['init', 'thesiss', 'x'],
    ['init', 'slides'],
    ['init', 'slides', 'x'],
    ['init', 'foo', 'bar'],
    ['init', 'a', 'b', 'c'],
    ['init', '--here', 'x'],
    ['init', '--main', 'x'],
    ['init', '--agents'],
    ['init', '--dry-run'],
    ['init', '--bogus'],
    ['init', '--json'],
    ['init', 'paper', '--json'],
    ['init', '--no-git', '--json'],
    ['init', '--no-git'],
    ['init', '--yes'],
    ['init', '-y', 'paper'],
    ['init', '--help'],
    ['init', '-h'],
    ['init', '.'],
    ['init', 'x\u001b[31m'],
  ]) {
    step(args);
    step(args, undefined, GIT_USER);
  }
  step(['init', 'paper', 'full'], (d) => {
    mkdirSync(join(d, 'full'));
    writeFileSync(join(d, 'full', 'keep.txt'), 'k\n');
  });
  step(['init', 'paper', 'full', '--force'], (d) => {
    mkdirSync(join(d, 'full'));
    writeFileSync(join(d, 'full', 'keep.txt'), 'k\n');
    writeFileSync(join(d, 'full', 'main.tex'), 'old\n');
  });
  step(['init', '.'], (d) => writeFileSync(join(d, 'x'), '1'));
  step(['init', '.', '--force'], (d) => writeFileSync(join(d, 'x'), '1'));
  step(['init', 'paper', 'empty'], (d) => mkdirSync(join(d, 'empty')));
  {
    // A target outside the current folder: an absolute path into another temporary folder.
    const dir = w.dir();
    const elsewhere = w.dir();
    const args = ['init', 'paper', join(elsewhere, 'p')];
    out.push([w.run(args, { cwd: dir }), tree(dir), tree(elsewhere)]);
    out.push([w.run(['init', 'paper', '../..'], { cwd: join(dir) }), tree(dir)]);
  }
  step(['init', 'paper', 'link/x'], (d) => symlinkSync(tmpdir(), join(d, 'link')));
  step(['init', 'paper', 'dangle'], (d) => symlinkSync('/nonexistent-ovf/x', join(d, 'dangle')));
  step(['init', 'paper', 'sub'], (d) => {
    git(d, 'init', '-q', '-b', 'main');
  });
  return out;
});

const ADOPT_FLAGS = [
  [],
  ['--json'],
  ['--dry-run'],
  ['--dry-run', '--json'],
  ['--yes'],
  ['--agents'],
  ['--ci'],
  ['--make'],
  ['--hooks'],
  ['--vscode'],
  ['--all'],
  ['--all', '--json'],
  ['--all', '--dry-run'],
  ['--all', '--vscode'],
  ['--agents', '--ci', '--make', '--force'],
];

// init --here and adopt: detection and the files written, in projects of many shapes.
scenario('adopt-detect', (w) => {
  const out = [];
  const projects = {
    plain: { 'main.tex': DOC },
    'named-paper': { 'paper.tex': DOC, 'refs.bib': BIB },
    'two-roots': { 'a.tex': DOC, 'b.tex': DOC },
    'two-with-pdf': { 'a.tex': DOC, 'b.tex': DOC, 'b.pdf': '%PDF-1.5\n' },
    empty: {},
    biblatex: {
      'main.tex':
        '\\documentclass{article}\n\\usepackage[backend=bibtex]{biblatex}\n\\addbibresource{lib/refs.bib}\n\\begin{document}\n\\printbibliography\n\\end{document}\n',
      'lib/refs.bib': BIB,
    },
    'biblatex-biber': {
      'main.tex':
        '\\documentclass{article}\n\\usepackage{biblatex}\n\\addbibresource[location=local]{a.bib}\n\\addbibresource{https://x.org/b.bib}\n\\addbibresource{../up.bib}\n\\begin{document}\nx\n\\end{document}\n',
      'a.bib': BIB,
    },
    bibtex: {
      'main.tex':
        '\\documentclass{article}\n\\begin{document}\n\\bibliographystyle{plain}\n\\bibliography{one, two.bib,,/abs}\n\\end{document}\n',
      'one.bib': BIB,
    },
    'bib-in-subdir-main': {
      'sub/main.tex':
        '\\documentclass{article}\n\\begin{document}\n\\bibliography{refs}\n\\end{document}\n',
      'main.tex': DOC,
    },
    'root-bibs': { 'main.tex': DOC, 'z.bib': BIB, 'a.bib': BIB, 'dir.bib/x': 'x' },
    fontspec: {
      'main.tex':
        '\\documentclass{article}\n\\usepackage{fontspec}\n\\begin{document}\nx\n\\end{document}\n',
    },
    xetex: {
      'main.tex':
        '\\documentclass{article}\n\\usepackage[a]{unicode-math}\n\\XeTeX\n\\begin{document}\nx\n\\end{document}\n',
    },
    xecjk: {
      'main.tex':
        '\\documentclass{article}\n\\usepackage{fontspec}\n\\usepackage{xeCJK}\n\\begin{document}\nx\n\\end{document}\n',
    },
    docmeta: {
      'main.tex':
        '\\DocumentMetadata{lang=en}\n\\documentclass{article}\n\\usepackage{luacode}\n\\begin{document}\nx\n\\end{document}\n',
    },
    'magic-xe': { 'main.tex': `% !TEX program = XeLaTeX\n${DOC}` },
    'magic-ts': { 'main.tex': `%!TeX TS-program = pdftex\n${DOC}` },
    'magic-latex': { 'main.tex': `% !TEX program = latex\n${DOC}` },
    'rc-mode4': { 'main.tex': DOC, '.latexmkrc': '$pdf_mode = 4;\n' },
    'rc-mode5': { 'main.tex': DOC, latexmkrc: '$pdf_mode=5; # note\n' },
    'rc-mode1': { 'main.tex': DOC, '.latexmkrc': '$pdf_mode = 1;\n' },
    'rc-named': {
      'main.tex': DOC,
      '.latexmkrc': "$pdflatex = 'xelatex -interaction=nonstopmode %O %S';\n",
    },
    'rc-lua': {
      'main.tex': DOC,
      '.latexmkrc': '$pdflatex = "lualatex %O %S";\n',
    },
    'rc-commented': { 'main.tex': DOC, '.latexmkrc': '# $pdf_mode = 4;\n$out_dir = "build";\n' },
    'rc-jobname': { 'main.tex': DOC, '.latexmkrc': "$jobname = 'thesis';\n$out_dir='out';\n" },
    'rc-unsafe-jobname': { 'main.tex': DOC, '.latexmkrc': "$jobname = '-x y';\n" },
    'rc-empty': { 'main.tex': DOC, '.latexmkrc': '\n' },
    thesis: {
      'main.tex': '\\documentclass{report}\n\\begin{document}\n\\chapter{A}\nx\n\\end{document}\n',
    },
    'thesis-name': {
      'main.tex': '\\documentclass{mythesis}\n\\begin{document}\nx\n\\end{document}\n',
    },
    acm: {
      'main.tex': '\\documentclass[sigconf]{acmart}\n\\begin{document}\nx\n\\end{document}\n',
    },
    neurips: {
      'main.tex':
        '\\documentclass{article}\n\\usepackage{neurips_2025}\n\\begin{document}\nx\n\\end{document}\n',
      'neurips_2025.sty': '%\n',
    },
    'style-files': {
      'main.tex': DOC,
      'llncs.cls': '%\n',
      'sub/IEEEtran.cls': '%\n',
      'sub/x.bst': '%\n',
    },
    'comments-only': {
      'main.tex': '% \\documentclass{article}\n\\documentclass{article}\n% \\bibliography{no}\n',
    },
    'crlf-tex': { 'main.tex': DOC.replace(/\n/g, '\r\n') },
    'unicode-names': { 'tésis.tex': DOC, 'x y.tex': DOC.replace('article', 'book') },
    'space-name': { 'my paper.tex': DOC },
    'upper-ext': { 'Paper.TEX': DOC },
    'no-class': { 'main.tex': 'hello\n' },
    'hidden-dirs': { 'main.tex': DOC, '.git/x': 'x', 'node_modules/p/x.tex': DOC },
    'with-end-label': {
      'main.tex': `\\documentclass{article}\n\\usepackage{iclr2026_conference}\n\\begin{document}\n\\end{document}\n`,
      'iclr2026_conference.sty': '%\n',
    },
  };
  for (const [name, files] of Object.entries(projects)) {
    for (const flags of ADOPT_FLAGS) {
      for (const cmd of [['init', '--here'], ['adopt']]) {
        // Both spellings only for the plain flag sets; the rest use init --here.
        if (cmd[0] === 'adopt' && flags.length > 1) continue;
        const dir = w.dir();
        for (const [f, text] of Object.entries(files)) {
          mkdirSync(join(dir, f, '..'), { recursive: true });
          writeFileSync(join(dir, f), text);
        }
        const args = [...cmd, ...flags];
        out.push([name, args, w.run(args, { cwd: dir }), tree(dir)]);
        // A second run changes nothing.
        out.push([name, args, 'again', w.run(args, { cwd: dir }), tree(dir)]);
      }
    }
  }
  return out;
});

// init --here: --main, usage errors, existing files, merge of hook settings, git hooks.
scenario('adopt-files', (w) => {
  const out = [];
  const make = (files = {}, git_ = false) => {
    const dir = git_ ? repoWith(w, {}, false) : w.dir();
    for (const [f, text] of Object.entries(files)) {
      mkdirSync(join(dir, f, '..'), { recursive: true });
      writeFileSync(join(dir, f), text);
    }
    return dir;
  };
  const go = (args, files, opts = {}) => {
    const dir = make(files, opts.git);
    if (opts.setup) opts.setup(dir);
    out.push([args, w.run(args, { cwd: dir, env: opts.env }), tree(dir)]);
  };
  const base = { 'main.tex': DOC, 'other.tex': DOC };
  for (const args of [
    ['init', '--here', '--main', 'other.tex'],
    ['init', '--here', '--main', 'nope.tex'],
    ['init', '--here', '--main', '../x.tex'],
    ['init', '--here', '--main', 'a b.tex'],
    ['init', '--here', '--main'],
    ['init', '--here', '--main', '-x'],
    ['init', '--here', 'foo'],
    ['init', '--here', '--bogus'],
    ['adopt', '--main', 'other.tex', '--json'],
    ['adopt', '--help'],
    ['adopt', '-h'],
    ['adopt', 'x'],
    ['adopt', '--no-git'],
  ])
    go(args, base);
  const settings = JSON.stringify({ permissions: { allow: ['Bash(ls)'] } }, null, 2);
  for (const args of [
    ['adopt', '--agents'],
    ['adopt', '--agents', '--force'],
    ['adopt', '--agents', '--json'],
    ['adopt', '--all', '--force'],
  ]) {
    go(args, { 'main.tex': DOC, '.claude/settings.json': settings });
    go(args, { 'main.tex': DOC, '.claude/settings.json': 'not json' });
    go(args, { 'main.tex': DOC, '.claude/settings.json': '[]' });
    go(args, { 'main.tex': DOC, '.claude/settings.json': '{"hooks": 1}' });
    go(args, { 'main.tex': DOC, 'AGENTS.md': 'mine\n', 'CLAUDE.md': 'mine\n' });
    go(args, { 'main.tex': DOC, 'overfull.yml': 'main: main.tex\n' });
    go(args, { 'main.tex': DOC, Makefile: 'all:\n\techo\n', '.vscode/tasks.json': '{}' });
    go(
      args,
      { 'main.tex': DOC },
      {
        setup: (d) => {
          mkdirSync(join(d, '.claude'));
          symlinkSync('elsewhere', join(d, '.claude', 'skills'));
        },
      },
    );
    go(
      args,
      { 'main.tex': DOC },
      {
        setup: (d) => {
          mkdirSync(join(d, '.claude', 'skills'), { recursive: true });
        },
      },
    );
    go(
      args,
      { 'main.tex': DOC },
      {
        setup: (d) => {
          mkdirSync(join(d, '.claude'));
          symlinkSync('../.agents/skills', join(d, '.claude', 'skills'));
        },
      },
    );
    go(
      args,
      { 'main.tex': DOC },
      {
        setup: (d) => {
          symlinkSync('main.tex', join(d, 'AGENTS.md'));
          mkdirSync(join(d, 'Makefile'));
        },
      },
    );
    go(
      args,
      { 'main.tex': DOC },
      {
        setup: (d) => {
          symlinkSync(tmpdir(), join(d, '.github'));
        },
      },
    );
    go(
      args,
      { 'main.tex': DOC },
      {
        setup: (d) => {
          symlinkSync('/nonexistent-ovf/x', join(d, '.github'));
        },
      },
    );
  }
  for (const args of [
    ['adopt', '--hooks'],
    ['adopt', '--hooks', '--dry-run'],
    ['adopt', '--hooks', '--json'],
    ['adopt', '--all', '--json'],
  ]) {
    go(args, { 'main.tex': DOC }, { git: true });
    go(args, { 'main.tex': DOC });
    go(
      args,
      { 'main.tex': DOC },
      {
        git: true,
        setup: (d) => {
          mkdirSync(join(d, '.git', 'hooks'), { recursive: true });
          writeFileSync(join(d, '.git', 'hooks', 'pre-commit'), '#!/bin/sh\nexit 0\n');
        },
      },
    );
    go(
      args,
      { 'main.tex': DOC },
      {
        git: true,
        setup: (d) => git(d, 'config', 'core.hooksPath', '/tmp/ovf-hooks-never'),
      },
    );
  }
  // The mailto offer is a question: only asked on a terminal, so a hint is printed here.
  go(['adopt', '--yes'], { 'main.tex': DOC }, { env: GIT_USER });
  return out;
});

/** The files of an archive: unpacked into a new folder and listed like `tree`. */
function untar(w, file) {
  const dir = w.dir();
  try {
    execFileSync('tar', ['-xzf', file, '-C', dir], { stdio: 'ignore' });
  } catch {
    return undefined;
  }
  return tree(dir);
}

// pack: the archive of a built project, in many shapes of command line.
scenario('pack', (w) => {
  const out = [];
  const bin = w.dir();
  writeFileSync(
    join(bin, 'pdflatex'),
    '#!/bin/sh\nfor a; do last="$a"; done\ntouch "${last%.tex}.pdf"\n',
    { mode: 0o755 },
  );
  const badBin = w.dir();
  writeFileSync(
    join(badBin, 'pdflatex'),
    '#!/bin/sh\necho "main.tex:3: Undefined control sequence."\necho "! Emergency stop."\nexit 1\n',
    { mode: 0o755 },
  );
  const sub = {
    'main.tex':
      '%!TEX root = main.tex\n\\documentclass{article} % Jane Doe wrote this\n\\begin{document}\n% a note from Alice Smith\n\\input{sec}\n\\includegraphics{fig/a.png}\n\\end{document}\n',
    'sec.tex': 'Section % secret\n',
    'fig/a.png': 'png',
    'fig/unused.png': 'png',
    'refs.bib': BIB,
    'notes.txt': 'n',
    'Main.TEX': 'x',
    'main.aux': 'aux',
    'overfull.yml': 'main: main.tex\nbib: [refs.bib]\n',
    'main.bbl': '\\begin{thebibliography}{1}\\end{thebibliography}\n',
    '.git/HEAD': 'ref',
    '.hidden': 'h',
    'node_modules/x/y.tex': 'x',
  };
  const built = (dir, fls) => {
    writeFileSync(
      join(dir, 'main.fls'),
      fls ??
        `PWD ${dir}\nINPUT ${dir}/main.tex\nINPUT ${dir}/sec.tex\nINPUT ${dir}/fig/a.png\nINPUT /usr/share/texlive/x.sty\nINPUT ${dir}/main.bbl\nINPUT ${dir}/main.aux\nINPUT ${dir}/../outside.tex\nOUTPUT ${dir}/main.pdf\n`,
    );
  };
  const go = (args, files = sub, opts = {}) => {
    const dir = w.dir();
    for (const [f, text] of Object.entries(files)) {
      if (text === undefined) continue;
      mkdirSync(join(dir, f, '..'), { recursive: true });
      writeFileSync(join(dir, f), text);
    }
    if (opts.built !== false) built(dir);
    if (opts.setup) opts.setup(dir);
    const r = w.run(args, { cwd: dir, env: opts.env });
    const archives = [];
    for (const a of ['overfull-pack.tar.gz', 'x.tgz', 'sub/y.tar.gz', 'out/z.tar.gz']) {
      const t = untar(w, join(dir, a));
      if (t) archives.push([a, t]);
    }
    out.push([args, r, tree(dir), archives]);
  };
  const withPdflatex = { PATH: `${bin}:${process.env.PATH}` };
  const withBad = { PATH: `${badBin}:${process.env.PATH}` };
  for (const args of [
    ['pack'],
    ['pack', '--json'],
    ['pack', '--list'],
    ['pack', '--list', '--json'],
    ['pack', '--strip-comments'],
    ['pack', '--strip-comments', '--json'],
    ['pack', '--out', 'x.tgz'],
    ['pack', '--out', 'sub/y.tar.gz', '--json'],
    ['pack', '--out', '../escape.tgz'],
    ['pack', '--main', 'sec.tex'],
    ['pack', '--main', 'nope.tex'],
    ['pack', '--main', '../x.tex'],
    ['pack', '--main'],
    ['pack', '--verify', '--list'],
    ['pack', '--bogus'],
    ['pack', '--help'],
    ['pack', '-h'],
    ['pack', 'extra'],
    ['pack', '--config', 'nope.yml'],
  ]) {
    go(args);
    go(args, sub, { env: withPdflatex });
  }
  for (const args of [
    ['pack', '--verify'],
    ['pack', '--verify', '--json'],
    ['pack', '--verify', '--strip-comments'],
  ]) {
    // A verify that succeeds runs `check --profile arxiv` on the archive: not compared until
    // `check` is in the Rust binary.
    go(args, sub, { env: withBad });
  }
  go(['pack'], { 'main.tex': DOC }, { built: false });
  go(['pack', '--json'], { 'main.tex': DOC }, { built: false });
  go(['pack'], sub, { setup: (d) => rmSync(join(d, 'main.bbl')) });
  go(['pack'], sub, { setup: (d) => symlinkSync('sec.tex', join(d, 'link.tex')) });
  go(['pack'], sub, { setup: (d) => writeFileSync(join(d, 'overfull-pack.tar.gz'), 'old') });
  go(['pack', '--out', 'out/z.tar.gz'], sub, {
    setup: (d) => symlinkSync(tmpdir(), join(d, 'out')),
  });
  go(['pack', '--out', 'out/z.tar.gz'], sub);
  go(['pack'], { ...sub, 'main.tex': undefined, 'a.tex': DOC, 'b.tex': DOC });
  go(['pack', '--main', 'a.tex'], { 'a.tex': DOC, 'b.tex': DOC, 'overfull.yml': 'bib: []\n' });
  go(['pack', '--json'], { ...sub, 'big.bin': 'x'.repeat(10 * 1024 * 1024 + 1) });
  go(['pack'], { ...sub, 'Sec.tex': 'case', 'sec.TEX': 'x' });
  go(['pack'], { ...sub, 'main.tex': `\\pdfoutput=1\n${sub['main.tex']}` });
  return out;
});

// mcp: the JSON-RPC protocol (both eras), the tool list with every schema, argument validation
// and the tools whose commands are in the Rust binary.
scenario('mcp', (w) => {
  const out = [];
  const META = 'io.modelcontextprotocol/protocolVersion';
  const CAPS = 'io.modelcontextprotocol/clientCapabilities';
  const modern = (id, method, params = {}) => ({
    jsonrpc: '2.0',
    id,
    method,
    params: { ...params, _meta: { [META]: '2026-07-28', [CAPS]: {} } },
  });
  const legacy = (id, method, params) => ({ jsonrpc: '2.0', id, method, params });
  const call = (id, name, args, mk = modern) => mk(id, 'tools/call', { name, arguments: args });
  const dir = w.dir();
  writeFileSync(join(dir, 'overfull.yml'), 'main: main.tex\n');
  writeFileSync(join(dir, 'main.tex'), DOC);
  writeFileSync(join(dir, 'main.fls'), `PWD ${dir}\nINPUT ${dir}/main.tex\n`);
  const init = legacy(1, 'initialize', { protocolVersion: '2025-06-18' });
  const ready = { jsonrpc: '2.0', method: 'notifications/initialized' };
  const sessions = [
    [init, ready, legacy(2, 'tools/list'), legacy(3, 'ping')],
    [legacy(2, 'tools/list')],
    [legacy(1, 'ping'), legacy(2, 'nope')],
    [
      legacy(1, 'initialize', { protocolVersion: '1999-01-01' }),
      ready,
      legacy(2, 'tools/list', {}),
    ],
    [legacy(1, 'initialize', {}), legacy(2, 'initialize', { protocolVersion: 5 })],
    [modern(1, 'tools/list'), modern(2, 'ping'), modern(3, 'server/discover')],
    [
      legacy(1, 'server/discover'),
      { ...modern(2, 'tools/list'), params: { _meta: { [META]: '2025-01-01' } } },
    ],
    [{ ...modern(1, 'tools/list'), params: { _meta: { [META]: '2026-07-28' } } }],
    [{ ...modern(1, 'tools/list'), params: { _meta: { [META]: 5, [CAPS]: {} } } }],
    [
      modern(1, 'nope'),
      modern('s', 'nope'),
      { ...modern(2, 'ping'), params: 5 },
      { ...modern(3, 'ping'), params: [] },
    ],
    [
      call(1, 'explain', { rule: 'overfull-box' }),
      call(2, 'explain', {}),
      call(3, 'explain', { rule: '  ' }),
      call(4, 'explain', { rule: 'no-such-rule' }),
    ],
    [
      call(1, 'explain', { rule: 5 }),
      call(2, 'explain', { bogus: 1 }),
      call(3, 'explain', { rule: 'x'.repeat(101) }),
      call(4, 'explain', null),
    ],
    [
      call(1, 'nope', {}),
      { ...modern(2, 'tools/call', {}) },
      { ...modern(3, 'tools/call', { name: 5 }) },
      call(4, 'explain', []),
    ],
    [
      call(1, 'check', { profile: 'a b' }),
      call(2, 'check', { checks: ['nope'] }),
      call(3, 'check', { checks: 'x' }),
      call(4, 'check', { maxProblems: 1.5 }),
      call(5, 'check', { maxProblems: -1 }),
      call(6, 'check', { cursor: 'x'.repeat(201) }),
      call(7, 'check', { cursor: 'AAAA' }),
      call(8, 'check', { main: '../x.tex' }),
      call(9, 'check', { main: 'a b.tex' }),
      call(10, 'check', { offline: 'yes' }),
      call(11, 'check', { checks: new Array(6).fill('build') }),
    ],
    [
      call(1, 'cite', {}),
      call(2, 'cite', { query: '' }),
      call(3, 'cite', { query: 'x', year: 999 }),
      call(4, 'cite', { query: 'x', key: 'a b' }),
      call(5, 'cite', { query: 'x'.repeat(501) }),
    ],
    [
      call(1, 'pages', {}),
      call(2, 'pages', { range: '1-30' }),
      call(3, 'pages', { range: 'x' }),
      call(4, 'pages', { range: '0' }),
      call(5, 'pages', { range: '1-21' }),
    ],
    [
      call(1, 'pack', { listOnly: true }),
      call(2, 'pack', { listOnly: true, stripComments: true }),
      call(3, 'pack', { main: 'nope.tex', listOnly: true }),
      call(4, 'pack', { main: '../x.tex' }),
      call(5, 'pack', { listOnly: 'yes' }),
    ],
    [call(1, 'fix_preview', { rule: 'BAD' }), call(2, 'fix_preview', { main: '../x' })],
    [call(2, 'doctor', { x: 1 })],
    [call(2, 'build', { main: '../x.tex' })],
    [
      init,
      ready,
      call(2, 'explain', { rule: 'overfull-box' }, legacy),
      legacy(3, 'tools/call', { name: 'explain' }),
    ],
  ];
  const raw = [
    '',
    'not json',
    '[]',
    '{}',
    '{"jsonrpc":"2.0"}',
    '{"jsonrpc":"2.0","id":1}',
    '{"jsonrpc":"2.0","id":1,"result":{}}',
    '{"jsonrpc":"2.0","id":null,"method":"ping"}',
    '{"jsonrpc":"2.0","id":true,"method":"ping"}',
    '{"jsonrpc":"2.0","id":1.5,"method":"ping"}',
    '{"jsonrpc":"2.0","id":"a\\u00e9","method":"ping"}',
    '{"jsonrpc":"2.0","id":1,"method":5}',
    '{"jsonrpc":"1.0","id":1,"method":"ping"}',
    '{"jsonrpc":"2.0","method":"ping"}',
    '{"jsonrpc":"2.0","id":1,"method":"ping"}\r',
    `{"jsonrpc":"2.0","id":1,"method":"${'m'.repeat(300)}"}`,
    `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"_meta":{"${META}":"2026-07-28","${CAPS}":{}},"name":"${'n'.repeat(300)}"}}`,
    '{"jsonrpc":"2.0","id":9007199254740993,"method":"ping"}',
    '{"jsonrpc":"2.0","id":1e3,"method":"ping"}',
    '{"jsonrpc":"2.0","id":1,"id":2,"method":"ping"}',
    ' '.repeat(4 * 1024 * 1024 + 10),
  ];
  const texts = [
    ...sessions.map((s) => s.map((m) => JSON.stringify(m)).join('\n')),
    ...sessions.map((s) => `${s.map((m) => JSON.stringify(m)).join('\r\n')}\n`),
    ...raw.map((r) => `${r}\n`),
    ...raw.map((r) => r),
    `${raw[1]}\n${JSON.stringify(sessions[5][0])}\n`,
    '﻿{"jsonrpc":"2.0","id":1,"method":"ping"}\n',
    '{"jsonrpc":"2.0","id":1,"method":"ping"}\n\n\n{"jsonrpc":"2.0","id":2,"method":"ping"}',
  ];
  for (const flags of [[], ['--allow-build']]) {
    for (const t of texts) {
      const r = w.run(['mcp', ...flags, '--cwd', dir], { cwd: dir, input: t });
      // Replies of requests that wait for a tool come later than the others in the Node.js
      // server; a client matches them by id, so the lines are compared as a set.
      out.push([flags, { ...r, stdout: r.stdout.split('\n').sort().join('\n') }]);
    }
  }
  for (const args of [
    ['mcp', '--help'],
    ['mcp', '-h'],
    ['mcp', 'x'],
    ['mcp', '--bogus'],
    ['mcp', '--cwd'],
    ['mcp', '--cwd', 'nope'],
    ['mcp', '--cwd', 'main.tex'],
    ['mcp', '--allow-build=1'],
  ])
    out.push([args, w.run(args, { cwd: dir, input: '' })]);
  // From a subfolder the project above is found.
  mkdirSync(join(dir, 'sub'));
  out.push(
    w.run(['mcp'], {
      cwd: join(dir, 'sub'),
      input: `${JSON.stringify(call(1, 'pack', { listOnly: true }))}\n`,
    }),
  );
  out.push(
    w.run(['mcp', '--cwd', 'sub'], {
      cwd: dir,
      input: `${JSON.stringify(call(1, 'pack', { listOnly: true }))}\n`,
    }),
  );
  return out;
});

/** The part of `a` around where it first differs from `b` (all of it when short). */
function around(a, b) {
  a = String(a);
  b = String(b);
  if (a.length < 600) return JSON.stringify(a);
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  return `...${JSON.stringify(a.slice(Math.max(0, i - 200), i + 300))}`;
}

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
              `cli-differential: scenario ${name} step ${i} (${
                fa
                  .slice(0, i)
                  .reverse()
                  .find((t) => Array.isArray(t) || typeof t === 'string') ?? ''
              }): ${k} differs\n  node: ${around(x[k], y?.[k])}\n  rust: ${around(y?.[k], x[k])}`,
            );
          break;
        }
      }
    }
  }
  return { n, bad };
}
