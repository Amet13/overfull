import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  canAsk,
  type Io,
  noteProject,
  processIo,
  progressLine,
  testRefsTiming,
  useColor,
} from '../src/io.js';

const io = (over: Partial<Io> = {}): Io => ({
  cwd: '/p',
  env: {},
  stdout: () => {},
  stderr: () => {},
  isTTY: false,
  ...over,
});

afterEach(() => vi.unstubAllEnvs());

describe('io helpers', () => {
  it('processIo reads the real process', () => {
    const p = processIo();
    expect(p.cwd).toBe(process.cwd());
    expect(typeof p.isTTY).toBe('boolean');
  });
  it('useColor: NO_COLOR wins over FORCE_COLOR, which wins over the terminal', () => {
    expect(useColor(io({ isTTY: true }))).toBe(true);
    expect(useColor(io({ isTTY: true, env: { NO_COLOR: '1' } }))).toBe(false);
    expect(useColor(io({ isTTY: true, env: { NO_COLOR: '', FORCE_COLOR: '0' } }))).toBe(true);
    expect(useColor(io({ env: { FORCE_COLOR: '1' } }))).toBe(true);
    expect(useColor(io({ env: { FORCE_COLOR: '0' } }))).toBe(false);
    expect(useColor(io({ env: { NO_COLOR: '1', FORCE_COLOR: '1' } }))).toBe(false);
  });
  it('canAsk needs stdin and stdout terminals', () => {
    expect(canAsk(io({ isTTY: true, stdinIsTTY: true }))).toBe(true);
    expect(canAsk(io({ isTTY: true }))).toBe(false);
    expect(canAsk(io({ stdinIsTTY: true }))).toBe(false);
  });
  it('progressLine writes in place and clears when done', () => {
    expect(progressLine(io(), 'x')).toBeUndefined();
    const out: string[] = [];
    const line = progressLine(io({ stderrIsTTY: true, stderr: (s) => out.push(s) }), 'Checking');
    line?.(1, 3);
    line?.(3, 3);
    expect(out).toEqual(['\rChecking 1/3', '\r\u001b[K']);
  });
  it('noteProject prints only when a folder above is used', () => {
    const out: string[] = [];
    const i = io({ stderr: (s) => out.push(s) });
    noteProject(i, {});
    noteProject(i, { above: '/a/overfull.yml' });
    expect(out).toEqual(['Using /a/overfull.yml.\n']);
  });
  it('testRefsTiming is zero only in a test run with the variable set', () => {
    vi.stubEnv('VITEST', 'true');
    expect(testRefsTiming({ OVERFULL_TEST_NO_SPACING: '1' })).toEqual({
      arxivIntervalMs: 0,
      crossrefIntervalMs: 0,
      dblpSparqlIntervalMs: 0,
      retryDelayMs: 0,
    });
    expect(testRefsTiming({})).toEqual({});
    expect(testRefsTiming({ OVERFULL_TEST_NO_SPACING: '0' })).toEqual({});
    vi.stubEnv('VITEST', '');
    vi.stubEnv('NODE_ENV', 'production');
    expect(testRefsTiming({ OVERFULL_TEST_NO_SPACING: '1' })).toEqual({});
  });
});
