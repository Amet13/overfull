// Offline scenarios for `cite` and `build` in scripts/cli-differential.mjs.
//
// cite: both CLIs answer from the recorded reference indexes (OVERFULL_TEST_RECORDINGS with
// NODE_ENV=test; the Node.js CLI gets a replaying `fetch` from scripts/cli-differential-replay.mjs,
// the Rust binary has the same hook built in).
// build: stub latexmk, docker and tlmgr scripts on PATH write the logs of corpus/ and a stub PDF.
// What each CLI prints (stdout, stderr, exit code) and writes (the .bib, the arguments the stubs
// saw) must agree.

import {
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runScenarios } from './cli-differential-fixtures.mjs';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const REFS = join(ROOT, 'packages/core/test/fixtures/refs');
const RECORDINGS = [join(REFS, 'http.json'), join(REFS, 'http-sources.json')].join(',');
const PRELOAD = join(ROOT, 'scripts/cli-differential-replay.mjs');
const corpus = (id, file) => join(ROOT, 'corpus', id, file);

const scenarios = [];
const scenario = (name, fn) => scenarios.push({ name, fn });

/**
 * The Node.js CLI gets the replaying fetch (the Rust binary has the hook itself). `node` is given
 * by its absolute path: the build scenarios run with a PATH that holds only stub programs.
 */
const withReplay = (cmd) =>
  cmd[0] === 'node' ? [process.execPath, '--import', PRELOAD, ...cmd.slice(1)] : cmd;

const file = (w, path) => ({
  status: 0,
  stdout: existsSync(path) ? w.mask(readFileSync(path, 'utf8')) : '<missing>',
  stderr: '',
});

const LAMPORT = `@article{lamport1978time,
  author = {Lamport, Leslie},
  title = {Time, Clocks, and the Ordering of Events in a Distributed System},
  journal = {Communications of the ACM},
  year = {1978},
  doi = {10.1145/359545.359563}
}
`;
const OTHER = `@book{roe2019,
  title = {Another Book},
  author = {Roe, Rick},
  year = {2019},
}
`;

// ---------------------------------------------------------------------------------- cite

const CITE_ENV = {
  NODE_ENV: 'test',
  OVERFULL_TEST_NO_SPACING: '1',
  OVERFULL_TEST_RECORDINGS: RECORDINGS,
};

function citeProject(w, files = {}) {
  const dir = w.dir();
  writeFileSync(join(dir, 'overfull.yml'), 'main: main.tex\nbib: refs.bib\n');
  for (const [f, text] of Object.entries(files)) {
    mkdirSync(join(dir, f, '..'), { recursive: true });
    writeFileSync(join(dir, f), text);
  }
  return dir;
}

const QUERIES = [
  ['10.1145/359545.359563'],
  ['https://doi.org/10.1145/359545.359563'],
  ['arXiv:1706.03762'],
  ['1706.03762'],
  ['PMCID:PMC5598109'],
  ['PMC5598109'],
  ['PMID:19872477'],
  ['Paxos Made Simple', '--author', 'lamport', '--year', '2001'],
  ['Language Models are Few-Shot Learners', '--author', 'brown', '--year', '2020'],
  ['Deep Residual Learning for Image Recognition', '--author', 'he', '--year', '2013'],
  ['PMID:999999999'],
  ['Attention is all you need'],
  ['Attention is all you need', '--author', 'Vaswani'],
  ['Attention is all you need', '--year', '2017'],
  ['Literate programming'],
  ['Literate programming', '--author', 'Knuth'],
  ['Neural Certificates for Byzantine Fault Tolerant Replication'],
  ['Deep Residual Learning for Image Recognition'],
  ['In Search of an Understandable Consensus Algorithm'],
  ['10.9999/not-recorded'],
  ['2020.acl-main.1'],
];

scenario('cite-queries', (w) => {
  const out = [];
  for (const q of QUERIES) {
    for (const flags of [[], ['--json'], ['--dry-run']]) {
      const dir = citeProject(w, { 'refs.bib': LAMPORT });
      out.push([q, flags, w.run(['cite', ...q, ...flags], { cwd: dir, env: CITE_ENV })]);
      out.push(file(w, join(dir, 'refs.bib')));
    }
  }
  return out;
});

scenario('cite-ambiguous', (w) => {
  // Two works with one title, from a synthetic CrossRef answer (the other indexes are down).
  const out = [];
  const dir = citeProject(w, { 'refs.bib': OTHER });
  const item = (doi, family, year) => ({
    DOI: doi,
    type: 'journal-article',
    title: ['Consensus protocols'],
    author: [{ given: 'A.', family, sequence: 'first' }],
    'container-title': ['Journal of Things'],
    issued: { 'date-parts': [[year]] },
    URL: `https://doi.org/${doi}`,
  });
  const crossref =
    'application/json https://api.crossref.org/works?query.bibliographic=Consensus+protocols&rows=5&select=DOI%2CURL%2Ctype%2Ctitle%2Csubtitle%2Cauthor%2Cissued%2Cpublished-print%2Cpublished-online%2Ccontainer-title%2Cis-referenced-by-count';
  const down = { status: 503, contentType: 'text/plain', body: '' };
  const rec = join(dir, 'ambiguous.json');
  writeFileSync(
    rec,
    JSON.stringify({
      requests: {
        [crossref]: {
          status: 200,
          contentType: 'application/json',
          body: JSON.stringify({
            status: 'ok',
            message: { items: [item('10.1/aaa', 'Smith', 2001), item('10.1/bbb', 'Jones', 2005)] },
          }),
        },
      },
      hostFallbacks: { 'dblp.org': down, 'export.arxiv.org': down, 'api.openalex.org': down },
    }),
  );
  const env = { ...CITE_ENV, OVERFULL_TEST_RECORDINGS: rec };
  for (const flags of [[], ['--json'], ['--author', 'Smith'], ['--year', '2005', '--json']])
    out.push([flags, w.run(['cite', 'Consensus protocols', ...flags], { cwd: dir, env })]);
  out.push(file(w, join(dir, 'refs.bib')));
  return out;
});

scenario('cite-bib-states', (w) => {
  const out = [];
  const lamport = ['cite', '10.1145/359545.359563'];
  const states = {
    none: undefined,
    empty: '',
    other: OTHER,
    'other-no-newline': OTHER.trimEnd(),
    'other-blank': `${OTHER}\n`,
    crlf: OTHER.replaceAll('\n', '\r\n'),
    present: LAMPORT,
    'same-key-other-work': LAMPORT.replace('10.1145/359545.359563', '10.1/other').replace(
      'Time, Clocks, and the Ordering of Events in a Distributed System',
      'Something else entirely',
    ),
    'same-doi-escaped': LAMPORT.replace(
      '10.1145/359545.359563',
      'https://doi.org/10.1145/359545.359563',
    ).replace('lamport1978time', 'mine'),
  };
  for (const [name, text] of Object.entries(states)) {
    for (const flags of [[], ['--json'], ['--key', 'mine'], ['--key', 'lamport1978time']]) {
      const dir = citeProject(w, text === undefined ? {} : { 'refs.bib': text });
      out.push([name, flags, w.run([...lamport, ...flags], { cwd: dir, env: CITE_ENV })]);
      out.push(file(w, join(dir, 'refs.bib')));
    }
  }
  return out;
});

scenario('cite-usage', (w) => {
  const out = [];
  const dir = citeProject(w, { 'refs.bib': OTHER });
  const run = (...args) => out.push([args, w.run(['cite', ...args], { cwd: dir, env: CITE_ENV })]);
  run();
  run('   ');
  run('--json');
  run('10.1145/359545.359563', '--key', 'bad key');
  run('10.1145/359545.359563', '--key', '');
  run('10.1145/359545.359563', '--key', 'a{b}');
  run('10.1145/359545.359563', '--year', 'abc');
  run('10.1145/359545.359563', '--year', '99');
  run('10.1145/359545.359563', '--year', '2017.5');
  run('10.1145/359545.359563', '--year', '');
  run('10.1145/359545.359563', '--bogus');
  run('10.1145/359545.359563', '--bib', '../outside.bib');
  run('10.1145/359545.359563', '--bib', '/tmp/outside.bib');
  run('10.1145/359545.359563', '--config', 'missing.yml');
  run('--help');
  run('-h');
  // Several positionals form one query.
  run('Attention', 'is', 'all', 'you', 'need', '--dry-run');
  run('10.1145/359545.359563', '--bib', 'other.bib', '--mailto', 'me@example.org');
  out.push(file(w, join(dir, 'other.bib')));
  return out;
});

scenario('cite-offline-failures', (w) => {
  const out = [];
  // Nothing recorded at all: every source fails, with and without --json.
  const dir = citeProject(w, { 'refs.bib': OTHER });
  const env = {
    NODE_ENV: 'test',
    OVERFULL_TEST_NO_SPACING: '1',
    OVERFULL_TEST_RECORDINGS: join(dir, 'empty.json'),
  };
  writeFileSync(join(dir, 'empty.json'), '{"requests":{},"hostFallbacks":{}}');
  for (const q of [
    ['10.1145/359545.359563'],
    ['arXiv:1706.03762'],
    ['Attention is all you need'],
    ['PMID:19872477'],
  ]) {
    for (const flags of [[], ['--json']])
      out.push([q, flags, w.run(['cite', ...q, ...flags], { cwd: dir, env })]);
  }
  out.push(file(w, join(dir, 'refs.bib')));
  return out;
});

scenario('cite-subfolder', (w) => {
  const out = [];
  const dir = citeProject(w, { 'refs.bib': OTHER, 'sub/x.txt': '' });
  const cwd = join(dir, 'sub');
  out.push(w.run(['cite', '10.1145/359545.359563'], { cwd, env: CITE_ENV }));
  out.push(w.run(['cite', '10.1145/359545.359563', '--json'], { cwd, env: CITE_ENV }));
  out.push(w.run(['cite', 'arXiv:1706.03762', '--bib', 'new.bib'], { cwd, env: CITE_ENV }));
  out.push(file(w, join(dir, 'refs.bib')));
  out.push(file(w, join(dir, 'sub', 'new.bib')));
  return out;
});

// ---------------------------------------------------------------------------------- build

const LATEXMK = `#!/bin/sh
job=main; out=.; aux=
for a in "$@"; do
  case "$a" in
    -jobname=*) job=\${a#-jobname=};;
    -outdir=*) out=\${a#-outdir=};;
    -auxdir=*) aux=\${a#-auxdir=};;
  esac
done
[ -n "$aux" ] || aux=$out
[ -n "$STUB_ARGS" ] && printf 'latexmk' >> "$STUB_ARGS" && printf ' %s' "$@" >> "$STUB_ARGS" && printf '\\n' >> "$STUB_ARGS"
echo "Latexmk: applying rule 'lualatex'..."
echo "Run number 1 of rule 'lualatex'"
echo "Running 'biber main' ..."
echo "Run number 2 of rule 'pdflatex'"
echo "some other chatter"
mkdir -p "$out" "$aux"
log=$STUB_LOG
code=\${STUB_EXIT:-0}
if [ -n "$STUB_MARK" ] && [ -f "$STUB_MARK" ] && [ -n "$STUB_LOG2" ]; then log=$STUB_LOG2; code=0; fi
[ -n "$log" ] && cp "$log" "$aux/$job.log"
if [ "$STUB_PDF" = 1 ] || { [ "$STUB_PDF" = ok-after-install ] && [ "$code" = 0 ]; }; then printf '%%PDF-1.5\\nstub\\n' > "$out/$job.pdf"; fi
printf 'PWD %s\\nINPUT main.tex\\nINPUT /usr/share/texlive/x.sty\\n' "$PWD" > "$aux/$job.fls"
exit "$code"
`;
const DOCKER = `#!/bin/sh
here=$(dirname "$0")
[ -n "$STUB_ARGS" ] && printf 'docker' >> "$STUB_ARGS" && printf ' %s' "$@" >> "$STUB_ARGS" && printf '\\n' >> "$STUB_ARGS"
case "$1" in
  info) [ "$STUB_DOCKER" = down ] && exit 1; echo 28.0; exit 0;;
  image)
    if [ "$3" = --format ]; then
      if [ "$STUB_IMAGE_ENV" = none ]; then echo '["A=b"]'; else echo '["A=b","OVERFULL_TEX_INSTALL=1"]'; fi
    fi
    exit \${STUB_IMAGE:-0};;
  manifest) exit 0;;
  rm) exit 0;;
  exec)
    shift 2
    case "$1" in
      tlmgr) shift; exec "$here/tlmgr-in-image" "$@";;
      latexmk) shift; exec "$here/latexmk-in-image" "$@";;
    esac
    exit 1;;
  run)
    if [ "$2" = -d ]; then echo 0123456789abcdef0123; exit 0; fi
    [ -n "$STUB_RUN_EXIT" ] && { echo "$STUB_RUN_ERR" >&2; exit "$STUB_RUN_EXIT"; }
    while [ $# -gt 0 ] && [ "$1" != latexmk ]; do shift; done
    shift
    exec "$here/latexmk-in-image" "$@";;
esac
exit 1
`;
const TLMGR = `#!/bin/sh
[ -n "$STUB_ARGS" ] && printf 'tlmgr' >> "$STUB_ARGS" && printf ' %s' "$@" >> "$STUB_ARGS" && printf '\\n' >> "$STUB_ARGS"
case "$1" in
  search) f=\${4#/}; b=\${f%.*}; printf '%s:\\n\\ttexmf-dist/tex/latex/%s/%s\\nother:\\n\\ttexmf-dist/x/not%s\\n' "$b" "$b" "$f" "$f";;
  install) [ -n "$STUB_MARK" ] && touch "$STUB_MARK"; exit \${STUB_INSTALL_EXIT:-0};;
esac
exit 0
`;

/** A folder of stub programs; PATH is that folder alone, plus links to the few tools they use. */
function stubs(w, names) {
  const bin = w.dir();
  for (const t of ['sh', 'cp', 'mkdir', 'touch', 'dirname', 'cat']) {
    for (const d of ['/usr/bin', '/bin']) {
      if (existsSync(join(d, t))) {
        symlinkSync(join(d, t), join(bin, t));
        break;
      }
    }
  }
  const text = {
    latexmk: LATEXMK,
    docker: DOCKER,
    tlmgr: TLMGR,
    'latexmk-in-image': LATEXMK,
    'tlmgr-in-image': TLMGR,
  };
  for (const n of names) {
    writeFileSync(join(bin, n), text[n]);
    chmodSync(join(bin, n), 0o755);
  }
  return bin;
}

const LOG = (id) => corpus(id, 'main.log');

function buildProject(w, id = 'clean-document', config = 'main: main.tex\n', extra = {}) {
  const dir = w.dir();
  writeFileSync(join(dir, 'overfull.yml'), config);
  writeFileSync(join(dir, 'main.tex'), readFileSync(corpus(id, 'main.tex'), 'utf8'));
  for (const [f, text] of Object.entries(extra)) {
    mkdirSync(join(dir, f, '..'), { recursive: true });
    writeFileSync(join(dir, f), text);
  }
  return dir;
}

function buildRun(w, dir, bin, args, env = {}, tag = 'a') {
  const argsFile = join(w.dir(), `args-${tag}`);
  const r = w.run(['build', ...args], {
    cwd: dir,
    env: { PATH: bin, STUB_ARGS: argsFile, ...env },
  });
  return [r, file(w, argsFile)];
}

scenario('build-local', (w) => {
  const out = [];
  const bin = stubs(w, ['latexmk']);
  const cases = [
    ['clean', 'clean-document', { STUB_LOG: LOG('clean-document'), STUB_PDF: '1' }],
    [
      'errors',
      'undefined-control-sequence',
      { STUB_LOG: LOG('undefined-control-sequence'), STUB_PDF: '1', STUB_EXIT: '12' },
    ],
    [
      'errors-no-pdf',
      'undefined-control-sequence',
      { STUB_LOG: LOG('undefined-control-sequence'), STUB_EXIT: '12' },
    ],
    ['overfull', 'overfull-hbox', { STUB_LOG: LOG('overfull-hbox'), STUB_PDF: '1' }],
    [
      'undefined-ref',
      'undefined-reference',
      { STUB_LOG: LOG('undefined-reference'), STUB_PDF: '1' },
    ],
    [
      'biblatex',
      'biblatex-undefined-citation',
      { STUB_LOG: LOG('biblatex-undefined-citation'), STUB_PDF: '1' },
    ],
    [
      'clean-but-exit-4',
      'clean-document',
      { STUB_LOG: LOG('clean-document'), STUB_PDF: '1', STUB_EXIT: '4' },
    ],
    ['clean-no-pdf', 'clean-document', { STUB_LOG: LOG('clean-document') }],
    ['no-log', 'clean-document', { STUB_EXIT: '12' }],
    ['multi-file', 'multi-file-chapters', { STUB_LOG: LOG('multi-file-chapters'), STUB_PDF: '1' }],
  ];
  for (const [name, id, env] of cases) {
    for (const flags of [[], ['--json'], ['--verbose'], ['--force', '--json'], ['-v', '--json']]) {
      const dir = buildProject(w, id);
      out.push([name, flags, ...buildRun(w, dir, bin, flags, env)]);
    }
  }
  return out;
});

scenario('build-up-to-date', (w) => {
  const out = [];
  const bin = stubs(w, ['latexmk']);
  const env = { STUB_LOG: LOG('clean-document'), STUB_PDF: '1' };
  const dir = buildProject(w);
  out.push(buildRun(w, dir, bin, [], env, 'a'));
  out.push(buildRun(w, dir, bin, [], env, 'b')); // up to date
  out.push(buildRun(w, dir, bin, ['--force'], env, 'c'));
  out.push(buildRun(w, dir, bin, ['--json'], env, 'd'));
  // The source is newer than the PDF: rebuilt.
  const later = new Date(Date.now() + 60000);
  utimesSync(join(dir, 'main.tex'), later, later);
  out.push(buildRun(w, dir, bin, [], env, 'e'));
  // The log asks for a rerun: rebuilt.
  return out;
});

scenario('build-config', (w) => {
  const out = [];
  const bin = stubs(w, ['latexmk']);
  const env = { STUB_LOG: LOG('clean-document'), STUB_PDF: '1' };
  const run = (name, dir, args, e = env) =>
    out.push([name, args, ...buildRun(w, dir, bin, args, e)]);
  run('outdir', buildProject(w, 'clean-document', 'main: main.tex\nbuild:\n  outDir: out\n'), []);
  run('outdir-json', buildProject(w, 'clean-document', 'main: main.tex\nbuild:\n  outDir: out\n'), [
    '--json',
  ]);
  run(
    'latexmkrc',
    buildProject(w, 'clean-document', 'main: main.tex\n', {
      '.latexmkrc': '$out_dir = "rcout";\n',
    }),
    [],
  );
  run(
    'latexmkrc-config',
    buildProject(w, 'clean-document', 'main: main.tex\nbuild:\n  outDir: out\n', {
      latexmkrc: '1;\n',
    }),
    [],
  );
  run('jobname', buildProject(w, 'clean-document', 'main: main.tex\njobname: paper\n'), []);
  run(
    'given-main',
    buildProject(w, 'clean-document', 'main: main.tex\n', {
      'other.tex': '\\documentclass{article}\\begin{document}x\\end{document}\n',
    }),
    ['other.tex'],
    {
      ...env,
    },
  );
  run(
    'given-main-jobname',
    buildProject(w, 'clean-document', 'main: main.tex\njobname: paper\n', { 'other.tex': 'x' }),
    ['other.tex'],
  );
  run(
    'no-config',
    (() => {
      const d = w.dir();
      writeFileSync(join(d, 'main.tex'), 'x');
      return d;
    })(),
    [],
  );
  run('engine-local', buildProject(w), ['--engine', 'local']);
  run(
    'engine-yml',
    buildProject(w, 'clean-document', 'main: main.tex\nbuild:\n  engine: local\n'),
    [],
  );
  run('verbose-failed', buildProject(w, 'undefined-control-sequence'), ['-v'], {
    STUB_LOG: LOG('undefined-control-sequence'),
    STUB_EXIT: '12',
  });
  // From a subfolder, and with --config.
  const dir = buildProject(w, 'clean-document', 'main: main.tex\n', { 'sub/x.txt': '' });
  out.push(buildRun(w, join(dir, 'sub'), bin, [], env, 's1'));
  out.push(buildRun(w, join(dir, 'sub'), bin, ['../main.tex', '--json'], env, 's2'));
  const d2 = buildProject(w, 'clean-document', 'main: main.tex\n');
  writeFileSync(join(d2, 'alt.yml'), 'main: main.tex\njobname: alt\n');
  out.push(buildRun(w, d2, bin, ['--config', 'alt.yml'], env, 'c1'));
  return out;
});

scenario('build-errors', (w) => {
  const out = [];
  const both = stubs(w, ['latexmk', 'docker', 'latexmk-in-image']);
  const none = stubs(w, []);
  const onlyDocker = stubs(w, ['docker', 'latexmk-in-image']);
  const env = { STUB_LOG: LOG('clean-document'), STUB_PDF: '1' };
  const run = (name, dir, bin, args, e = env) =>
    out.push([name, args, ...buildRun(w, dir, bin, args, e)]);
  const p = () => buildProject(w);
  run('help', p(), both, ['--help']);
  run('help-short', p(), both, ['-h']);
  run('two-files', p(), both, ['a.tex', 'b.tex']);
  run('bad-flag', p(), both, ['--bogus']);
  run('bad-engine', p(), both, ['--engine', 'tectonic']);
  run('bad-engine-json', p(), both, ['--engine', 'tectonic', '--json']);
  run('bad-image', p(), onlyDocker, ['--engine', 'docker', '--image', '-x']);
  run('bad-image2', p(), onlyDocker, ['--image', 'Bad Image']);
  run('local-missing', p(), none, ['--engine', 'local']);
  run('docker-down', p(), onlyDocker, ['--engine', 'docker'], { ...env, STUB_DOCKER: 'down' });
  run('auto-none', p(), none, []);
  run('auto-docker-down', p(), onlyDocker, [], { ...env, STUB_DOCKER: 'down' });
  run('no-docker-env', p(), onlyDocker, [], { ...env, OVERFULL_NO_DOCKER: '1' });
  run('main-given-missing', p(), both, ['nothere.tex']);
  run('main-yml-missing', buildProject(w, 'clean-document', 'main: nothere.tex\n'), both, []);
  run(
    'main-default-missing',
    (() => {
      const d = w.dir();
      return d;
    })(),
    both,
    [],
  );
  run('main-unsafe', p(), both, ['-x.tex']);
  run('main-outside', p(), both, ['../x.tex']);
  run('main-absolute-outside', p(), both, ['/etc/passwd']);
  run(
    'jobname-unsafe',
    buildProject(w, 'clean-document', 'main: main.tex\njobname: "a b"\n'),
    both,
    [],
  );
  run(
    'outdir-unsafe',
    buildProject(w, 'clean-document', 'main: main.tex\nbuild:\n  outDir: "a b"\n'),
    both,
    [],
  );
  run(
    'ambiguous-main',
    (() => {
      const d = w.dir();
      for (const f of ['a.tex', 'b.tex'])
        writeFileSync(join(d, f), '\\documentclass{article}\\begin{document}\\end{document}\n');
      return d;
    })(),
    both,
    [],
  );
  return out;
});

scenario('build-docker', (w) => {
  const out = [];
  const bin = stubs(w, ['docker', 'latexmk-in-image']);
  const env = { STUB_LOG: LOG('clean-document'), STUB_PDF: '1' };
  const run = (name, args, e = env, id = 'clean-document') =>
    out.push([name, args, ...buildRun(w, buildProject(w, id), bin, args, e)]);
  run('auto', []);
  run('auto-json', ['--json']);
  run('engine', ['--engine', 'docker']);
  run('image', ['--engine', 'docker', '--image', 'ghcr.io/amet13/overfull:4']);
  run('image-env', [], { ...env, OVERFULL_IMAGE: 'example/img:1' });
  run('image-pull', [], { ...env, STUB_IMAGE: '1' });
  run(
    'errors',
    ['--json'],
    { STUB_LOG: LOG('undefined-control-sequence'), STUB_PDF: '1', STUB_EXIT: '12' },
    'undefined-control-sequence',
  );
  run('run-125-missing', [], { ...env, STUB_RUN_EXIT: '125', STUB_RUN_ERR: 'manifest unknown' });
  run('run-125-other', [], { ...env, STUB_RUN_EXIT: '125', STUB_RUN_ERR: 'invalid reference' });
  run('verbose', ['-v'], env);
  return out;
});

scenario('build-install-on-demand', (w) => {
  const out = [];
  const bin = stubs(w, ['latexmk', 'tlmgr']);
  const dirs = () => buildProject(w, 'missing-package');
  const mark = () => join(w.dir(), 'installed');
  const base = {
    STUB_LOG: LOG('missing-package'),
    STUB_LOG2: LOG('clean-document'),
    STUB_PDF: 'ok-after-install',
    STUB_EXIT: '12',
  };
  out.push(['no-install-env', ...buildRun(w, dirs(), bin, [], { ...base, STUB_MARK: mark() })]);
  for (const flags of [[], ['--json']]) {
    out.push([
      'install',
      flags,
      ...buildRun(w, dirs(), bin, flags, { ...base, OVERFULL_TEX_INSTALL: '1', STUB_MARK: mark() }),
    ]);
  }
  out.push([
    'install-fails',
    ...buildRun(w, dirs(), bin, [], {
      ...base,
      OVERFULL_TEX_INSTALL: '1',
      STUB_MARK: mark(),
      STUB_INSTALL_EXIT: '1',
    }),
  ]);
  out.push([
    'still-missing',
    ...buildRun(w, dirs(), bin, [], {
      ...base,
      STUB_LOG2: LOG('missing-package'),
      OVERFULL_TEX_INSTALL: '1',
      STUB_MARK: mark(),
    }),
  ]);
  return out;
});

scenario('build-install-in-docker', (w) => {
  const out = [];
  const bin = stubs(w, ['docker', 'latexmk-in-image', 'tlmgr-in-image']);
  const mark = () => join(w.dir(), 'installed');
  const base = {
    STUB_LOG: LOG('missing-package'),
    STUB_LOG2: LOG('clean-document'),
    STUB_PDF: 'ok-after-install',
    STUB_EXIT: '12',
  };
  for (const [name, env, args] of [
    ['install', { OVERFULL_TEX_INSTALL: '1' }, []],
    ['install-json', { OVERFULL_TEX_INSTALL: '1' }, ['--json']],
    ['image-installs', {}, []],
    ['image-does-not', { STUB_IMAGE_ENV: 'none' }, []],
    ['install-fails', { OVERFULL_TEX_INSTALL: '1', STUB_INSTALL_EXIT: '1' }, []],
    ['still-missing', { OVERFULL_TEX_INSTALL: '1', STUB_LOG2: LOG('missing-package') }, []],
  ])
    out.push([
      name,
      ...buildRun(w, buildProject(w, 'missing-package'), bin, args, {
        ...base,
        ...env,
        STUB_MARK: mark(),
      }),
    ]);
  return out;
});

/** Runs the cite and build scenarios with both binaries. */
export function runCiteBuildScenarios(ref, bin, only) {
  return runScenarios(
    scenarios.map(({ name, fn }) => ({
      name,
      fn: (w) => fn(w),
    })),
    withReplay(ref),
    bin,
    only,
  );
}
