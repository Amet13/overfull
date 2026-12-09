import { appendFileSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import {
  CHECK_IDS,
  exitCodeFor,
  formatHuman,
  neutralizeWorkflowCommands,
  main as overfull,
  type RenderOptions,
  renderReport,
  reportTarget,
  runCheck,
  stopCommands,
  writeReport,
} from 'overfull';
import { readInputs } from './inputs.js';
import { escapeData, outputRecord } from './output.js';

type Env = Record<string, string | undefined>;

/** Runs the Action: checks, prints the report, writes the outputs; returns the exit code. */
export async function run(env: Env, write: (text: string) => void): Promise<number> {
  const setOutput = (name: string, value: string) => {
    const file = env.GITHUB_OUTPUT;
    if (file) appendFileSync(file, outputRecord(name, value));
    else write(`${name}=${escapeData(value)}\n`);
  };
  const workspace = env.GITHUB_WORKSPACE ?? process.cwd();
  const inputs = readInputs(env, workspace);
  for (const c of inputs.check.checks ?? []) {
    if (!(CHECK_IDS as readonly string[]).includes(c)) {
      throw new Error(`Unknown check "${c}" in input "checks"; use ${CHECK_IDS.join(', ')}`);
    }
  }
  const report = await runCheck(inputs.check);
  // Messages carry text from the log, PDF and .bib: never let a line act as a workflow
  // command. Neutralized, and printed inside stop-commands with a random token, so
  // the runner executes nothing from it even if a bypass of the neutralizer existed.
  const guard = stopCommands();
  write(
    `${guard.start}${neutralizeWorkflowCommands(formatHuman(report, { color: true, verbose: true }))}${guard.end}`,
  );

  const cwd = resolve(inputs.check.cwd ?? workspace);
  const render: RenderOptions = { cwd, env, root: relative(workspace, cwd) || '.' };
  if (inputs.annotations)
    write(renderReport(report, 'annotations', { ...render, annotationLimit: 50 }));
  // RUNNER_TEMP is private to the job; outside Actions use a fresh private folder,
  // never a predictable path in the shared temp directory.
  const reportDir = env.RUNNER_TEMP ?? mkdtempSync(join(tmpdir(), 'overfull-'));
  const reportPath = join(reportDir, 'overfull-report.json');
  writeFileSync(reportPath, renderReport(report, 'json', render));
  if (inputs.summary && env.GITHUB_STEP_SUMMARY) {
    // A summary over 1 MiB is not shown at all: it lists part of a long report.
    const fullReport =
      "Every item is in the JSON report named by this step's `report` output; upload it with `actions/upload-artifact` to keep it.";
    appendFileSync(
      env.GITHUB_STEP_SUMMARY,
      `${renderReport(report, 'markdown', { ...render, fullReport })}\n`,
    );
  }
  if (inputs.sarif) {
    // Inside the workspace the file must not be, or go through, a symlink: the
    // repository could point `overfull.sarif` at a file outside it.
    const target = reportTarget(workspace, inputs.sarif, 'Input "sarif"');
    writeReport(target, renderReport(report, 'sarif', render));
    setOutput('sarif', target.path);
  }
  let packFailed = false;
  if (inputs.pack) {
    // The same command a person runs: plan from the build's .fls, write inside the project.
    const out: string[] = [];
    const err: string[] = [];
    const argv = ['pack', `--out=${inputs.pack}`];
    if (inputs.packStripComments) argv.push('--strip-comments');
    const code = await overfull(argv, {
      cwd,
      env,
      isTTY: false,
      stdout: (s) => out.push(s),
      stderr: (s) => err.push(s),
    });
    write(`${guard.start}${neutralizeWorkflowCommands(err.join(''))}${guard.end}`);
    if (code === 0 || code === 1) setOutput('pack', resolve(cwd, inputs.pack));
    packFailed = code !== 0;
    if (packFailed)
      write(`::error::overfull pack failed (exit code ${code}); see the log above.\n`);
  }
  setOutput('status', report.status);
  setOutput('report', reportPath);
  const checkCode = exitCodeFor(report, inputs.failOn);
  return checkCode === 0 && packFailed ? 1 : checkCode;
}
