/** The report shapes the site reads: the JSON `overfull check --json` prints. */
export type Severity = 'error' | 'warning' | 'info';
export type CheckId = 'build' | 'output' | 'references' | 'accessibility' | 'venue';
export type CheckStatus = 'pass' | 'warn' | 'fail' | 'skipped';
export type ReportStatus = CheckStatus | 'incomplete';

export interface Location {
  file?: string;
  line?: number;
  column?: number;
  end_line?: number;
  end_column?: number;
  page?: number;
}

export interface Problem {
  rule: string;
  check: CheckId;
  severity: Severity;
  message: string;
  location?: Location;
  detail?: string;
  fix?: string;
  related?: number;
  evidence?: string;
  data?: Record<string, unknown>;
}

export interface CheckResult {
  check: CheckId;
  status: CheckStatus;
  problems: Problem[];
  summary?: string;
  skippedReason?: string;
  stats?: Record<string, number>;
  omitted?: { rule: string; severity: Severity; count: number }[];
}

export interface Report {
  tool: 'overfull';
  version: string;
  target?: string;
  status: ReportStatus;
  checks: CheckResult[];
}

export interface RuleInfo {
  id: string;
  check: CheckId;
  severity: Severity;
  title: string;
  summary: string;
  fix: string;
  corpus?: string;
}

export const CHECK_IDS: readonly CheckId[] = [
  'build',
  'output',
  'references',
  'accessibility',
  'venue',
];

/** Check status of a list of problems, as the checks compute it. */
export function statusOf(problems: Problem[]): 'pass' | 'warn' | 'fail' {
  if (problems.some((p) => p.severity === 'error')) return 'fail';
  if (problems.some((p) => p.severity === 'warning')) return 'warn';
  return 'pass';
}
