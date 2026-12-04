import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  detectProject,
  planAdopt,
  renderConfig,
  renderMakefile,
  renderWorkflow,
} from '../src/adopt.js';
import { loadConfig } from '../src/config.js';
import { main } from '../src/main.js';
import { agentKit } from '../src/templates.js';
import { memIo, tempCopy, tempDir } from './helpers.js';

const repo = fileURLToPath(new URL('../../../', import.meta.url));

function tree(dir: string, base = dir): string[] {
  const out: string[] = [];
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) out.push(...tree(p, base));
    else
      out.push(
        p
          .slice(base.length + 1)
          .split('\\')
          .join('/'),
      );
  }
  return out.sort();
}

describe('adopt: detection', () => {
  it('NeurIPS-style: article, local style file, pdfLaTeX, bibtex', () => {
    const d = detectProject(tempCopy('adopt/neurips-style'));
    expect(d).toMatchObject({
      main: 'main.tex',
      jobname: 'main',
      engine: 'pdflatex',
      bib: ['refs.bib'],
      backend: 'bibtex',
      documentClass: 'article',
      profile: 'generic',
    });
  });

  it('acmart with biblatex: biber and \\addbibresource', () => {
    const d = detectProject(tempCopy('adopt/acm-biblatex'));
    expect(d).toMatchObject({
      engine: 'pdflatex',
      bib: ['references.bib'],
      backend: 'biber',
      documentClass: 'acmart',
    });
  });

  it('thesis: report class with chapters, lualatex and jobname from .latexmkrc', () => {
    const d = detectProject(tempCopy('adopt/thesis'));
    expect(d).toMatchObject({
      main: 'thesis.tex',
      jobname: 'dissertation',
      engine: 'lualatex',
      engineFromLatexmkrc: true,
      bib: ['thesis-refs.bib'],
      backend: 'bibtex',
      profile: 'thesis',
    });
    expect(d.engineHow).toContain('.latexmkrc');
  });

  it('uses the venue data for a known style file', () => {
    const dir = tempCopy('adopt/neurips-style');
    const d = detectProject(dir, {
      styleLookup: (f) => (f === 'example_conf.sty' ? ['example-venue'] : []),
    });
    expect(d.profile).toBe('example-venue');
    expect(d.styleFiles).toEqual(['example_conf.sty']);
  });

  it('reads the engine from a % !TEX program line and from fontspec', () => {
    const a = tempDir();
    writeFileSync(
      join(a, 'main.tex'),
      '% !TEX program = xelatex\n\\documentclass{article}\\begin{document}x\\end{document}\n',
    );
    expect(detectProject(a)).toMatchObject({ engine: 'xelatex' });
    const b = tempDir();
    writeFileSync(
      join(b, 'main.tex'),
      '\\documentclass{article}\\usepackage{fontspec}\\begin{document}x\\end{document}\n',
    );
    expect(detectProject(b)).toMatchObject({ engine: 'lualatex' });
  });

  it('lists candidates and --main when several files have \\documentclass', async () => {
    const dir = tempDir();
    for (const n of ['a.tex', 'b.tex'])
      writeFileSync(join(dir, n), '\\documentclass{article}\\begin{document}\\end{document}\n');
    const io = memIo(dir);
    expect(await main(['init', '--here'], io)).toBe(2);
    expect(io.stderrText()).toContain('a.tex, b.tex');
    expect(io.stderrText()).toContain('--main');
    expect(readdirSync(dir).sort()).toEqual(['a.tex', 'b.tex']);
    const ok = memIo(dir);
    expect(await main(['init', '--here', '--main', 'b.tex'], ok)).toBe(0);
    expect(loadConfig(dir).main).toBe('b.tex');
  });
});

describe('adopt: generated files', () => {
  it.each(['neurips-style', 'acm-biblatex', 'thesis'])('overfull.yml loads back (%s)', (name) => {
    const dir = tempCopy(`adopt/${name}`);
    const d = detectProject(dir);
    writeFileSync(join(dir, 'overfull.yml'), renderConfig(d));
    const c = loadConfig(dir);
    expect(c.main).toBe(d.main);
    expect(c.jobname).toBe(d.jobname);
    expect(c.bib).toEqual(d.bib);
    expect(c.profile.id).toBe(d.profile);
    expect(c.references.requireCite).toBe(false);
    expect(c.mainSource).toBe('overfull.yml');
  });

  it('every setting line carries a comment on how it was found', () => {
    const yml = renderConfig(detectProject(tempCopy('adopt/neurips-style'))).split('\n');
    for (const key of ['main:', 'jobname:', 'bib:', 'profile:', 'checks:', 'requireCite:']) {
      const i = yml.findIndex((l) => l.trimStart().startsWith(key));
      expect(i, key).toBeGreaterThan(0);
      const here = yml[i] as string;
      const before = yml[i - 1] as string;
      expect(here.includes('#') || before.trimStart().startsWith('#'), key).toBe(true);
    }
  });

  it('CI workflow and Makefile build with overfull build in the slim image; .latexmkrc keeps the engine', () => {
    const lua = detectProject(tempCopy('adopt/thesis'));
    const wf = renderWorkflow(lua);
    expect(wf).toContain('      image: ghcr.io/amet13/overfull:4-slim\n');
    expect(wf).toContain('        run: overfull build\n');
    expect(wf).not.toMatch(/overfull:3\n|overfull:3 /);
    expect(wf).not.toContain('arXiv');
    expect(wf).toContain('actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1');
    const mk = renderMakefile(lua);
    expect(mk).toContain('IMAGE  ?= $(or $(OVERFULL_IMAGE),ghcr.io/amet13/overfull:4-slim)');
    expect(mk).toMatch(/\nbuild: ## .*\n\t\$\(RUN_OVERFULL\) build \$\(ARGS\)\n/);
    // pdfLaTeX: the engine reaches `overfull build` through the .latexmkrc init writes.
    const dir = tempCopy('adopt/neurips-style');
    const pdf = detectProject(dir);
    expect(renderMakefile(pdf)).toContain('LATEXMK_FLAGS ?= -pdf');
    const rc = planAdopt(pdf, { agents: false, ci: true, make: true }, dir).files.find(
      (f) => f.path === '.latexmkrc',
    );
    expect(String(rc?.content)).toContain('$pdf_mode = 1;');
  });

  it('the workflows reuse reference lookups, saved only from pushes to the default branch', () => {
    const generated = renderWorkflow(detectProject(tempCopy('adopt/thesis')));
    for (const [name, wf] of [
      ['generated', generated],
      [
        'paper',
        readFileSync(join(repo, 'templates/paper/.github/workflows/preflight.yml'), 'utf8'),
      ],
      [
        'thesis',
        readFileSync(join(repo, 'templates/thesis/.github/workflows/preflight.yml'), 'utf8'),
      ],
    ] as const) {
      const restore = wf.indexOf('uses: actions/cache/restore@');
      const check = wf.indexOf('run: overfull check --annotations');
      const save = wf.indexOf('uses: actions/cache/save@');
      expect(restore, name).toBeGreaterThan(0);
      expect(restore, name).toBeLessThan(check);
      expect(save, name).toBeGreaterThan(check);
      expect(wf, name).toContain('restore-keys: overfull-refs-\n');
      expect(wf.match(/path: ~\/\.cache\/overfull\n/g), name).toHaveLength(2);
      // The save step runs after a failed check too, and only on the default branch.
      expect(wf, name).toMatch(
        /if: \$\{\{ !cancelled\(\) && github\.event_name == 'push' && github\.ref_name == github\.event\.repository\.default_branch \}\}\n {8}uses: actions\/cache\/save@/,
      );
    }
  });

  it('the generated workflow pins the same action versions as the templates', () => {
    const pins = (wf: string) =>
      new Map([...wf.matchAll(/uses: ([\w./-]+)@([0-9a-f]{40})/g)].map((m) => [m[1], m[2]]));
    const generated = pins(renderWorkflow(detectProject(tempCopy('adopt/thesis'))));
    const template = pins(
      readFileSync(join(repo, 'templates/paper/.github/workflows/preflight.yml'), 'utf8'),
    );
    expect(generated.size).toBeGreaterThan(3);
    for (const [action, sha] of generated) expect(template.get(action), action).toBe(sha);
  });

  it('the workflow is called preflight, and the Makefile has the agent targets', () => {
    const d = detectProject(tempCopy('adopt/thesis'));
    const wf = renderWorkflow(d);
    expect(wf).toContain('name: preflight');
    expect(wf).toContain("if: github.event_name == 'pull_request' && (success() || failure())");
    const mk = renderMakefile(d);
    for (const line of [
      '\t$(RUN_OVERFULL) check $(ARGS)',
      '\t$(RUN_OVERFULL) cite $(ARGS)',
      '\t$(RUN_OVERFULL) explain $(RULE)',
      '\t$(RUN_OVERFULL) doctor',
    ])
      expect(mk).toContain(line);
    expect(mk).not.toContain('overfull-tex:dev');
  });

  it('the agent kit equals shared/agents and skills/ (one source, no drift)', () => {
    const kit = agentKit();
    expect(kit).toBeDefined();
    const byPath = new Map((kit ?? []).map((f) => [f.path, f.content]));
    const expected = new Map<string, Buffer>();
    for (const f of tree(join(repo, 'shared/agents')))
      expected.set(f, readFileSync(join(repo, 'shared/agents', f)));
    for (const skill of readdirSync(join(repo, 'skills'), { withFileTypes: true })) {
      if (!skill.isDirectory() || !existsSync(join(repo, 'skills', skill.name, 'SKILL.md')))
        continue;
      for (const f of tree(join(repo, 'skills', skill.name)))
        expected.set(
          `.agents/skills/${skill.name}/${f}`,
          readFileSync(join(repo, 'skills', skill.name, f)),
        );
    }
    expect([...byPath.keys()].sort()).toEqual([...expected.keys()].sort());
    for (const [p, c] of expected) expect(byPath.get(p)?.equals(c), p).toBe(true);
  });

  it('AGENTS.md does not assume the template layout', () => {
    const agents = readFileSync(join(repo, 'shared/agents/AGENTS.md'), 'utf8');
    expect(agents).toContain('Read `overfull.yml` first: main file');
    expect(agents).not.toMatch(/^\| `main\.tex` \|/m);
  });
});

describe('adopt: the project folder is checked before any write', () => {
  it('refuses to write through a symlink that leaves the project', async () => {
    const dir = tempCopy('adopt/neurips-style');
    const outside = tempDir();
    mkdirSync(join(dir, '.github'));
    const { symlinkSync } = await import('node:fs');
    symlinkSync(outside, join(dir, '.github', 'workflows'), 'dir');
    const io = memIo(dir);
    expect(await main(['init', '--here', '--all'], io)).toBe(2);
    expect(io.stderrText()).toMatch(/outside the project|leads outside/);
    expect(existsSync(join(dir, 'overfull.yml'))).toBe(false);
    expect(readdirSync(outside)).toEqual([]);
  });
});
