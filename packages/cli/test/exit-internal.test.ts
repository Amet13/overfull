/** Exit codes (issue 142): 2 for a usage error, 70 (EX_SOFTWARE) for an internal error. */
import { describe, expect, it, vi } from 'vitest';
import { EXIT_INTERNAL } from '../src/io.js';
import { memIo, tempDir } from './helpers.js';

vi.mock('../src/commands/explain.js', () => ({
  explainCommand: async () => {
    throw new TypeError('boom in a command');
  },
}));

const { main } = await import('../src/main.js');

describe('exit codes', () => {
  it('an internal error exits with 70, with the JSON error object under --json', async () => {
    expect(EXIT_INTERNAL).toBe(70);
    const json = memIo(tempDir());
    expect(await main(['explain', 'overfull-box', '--json'], json)).toBe(70);
    expect(JSON.parse(json.stdoutText())).toMatchObject({
      tool: 'overfull',
      schema_version: 1,
      error: { code: 'internal', message: 'boom in a command' },
    });
    const human = memIo(tempDir());
    expect(await main(['explain', 'overfull-box'], human)).toBe(70);
    expect(human.stderrText()).toContain('internal error: boom in a command');
  });

  it('a usage error still exits with 2', async () => {
    const io = memIo(tempDir());
    expect(await main(['check', '--no-such-flag'], io)).toBe(2);
    expect(await main(['nosuchcommand'], memIo(tempDir()))).toBe(2);
  });
});
