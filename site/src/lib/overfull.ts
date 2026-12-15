/**
 * Overfull's own data at build time (the rules, the venue profiles, the report formats and
 * the build log check), from the WebAssembly build the checks run on in the browser
 * (scripts/build-wasm.sh). Runs in Node, never in the browser.
 */
import { run } from '../scripts/overfull-inline';
import type { CheckResult, Report, RuleInfo } from './types';

const call = <T = string>(fn: string, ...args: unknown[]): T => run(fn, args) as T;

export const VERSION: string = call('version');

export function allRules(): RuleInfo[] {
  return JSON.parse(call('rules')) as RuleInfo[];
}

export function getRule(id: string): RuleInfo | undefined {
  const r = call<string | undefined>('rule', id);
  return r ? (JSON.parse(r) as RuleInfo) : undefined;
}

export interface VeraPdfClause {
  clause: string;
  title: string;
  summary: string;
  fix: string;
}

export function veraPdfClauses(): VeraPdfClause[] {
  return JSON.parse(call('veraPdfClauses')) as VeraPdfClause[];
}

/** The `build` and `output` checks of a build log, as `overfull check` reports them. */
export function analyzeLog(log: string): { build: CheckResult; output: CheckResult } {
  const report = JSON.parse(call('checkLog', log, 'main.tex')) as Report;
  return {
    build: report.checks.find((c) => c.check === 'build') as CheckResult,
    output: report.checks.find((c) => c.check === 'output') as CheckResult,
  };
}

/** The report as the terminal prints it, without colour. */
export function formatTerminal(report: Report): string {
  return call('render', JSON.stringify(report), 'terminal');
}

/** The report status of checks (`reportStatus`): the Rust code decides, through a render. */
export function reportStatusOf(checks: CheckResult[]): Report['status'] {
  const report = { tool: 'overfull', version: VERSION, status: 'pass', checks };
  return (JSON.parse(call('render', JSON.stringify(report), 'json')) as Report).status;
}

export interface ProfileChoice {
  id: string;
  name: string;
}

/** The profiles `overfull check --profile` takes: the built-in ones, then the venues. */
export function profiles(): { general: ProfileChoice[]; venues: ProfileChoice[] } {
  return JSON.parse(call('profiles'));
}
