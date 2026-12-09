/** `overfull mcp` as a command: arguments, project lookup, and serving a stream. */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { Readable } from 'node:stream';
import { describe, expect, it } from 'vitest';
import { mcpCommand } from '../src/commands/mcp.js';
import { UsageError } from '../src/io.js';
import { main } from '../src/main.js';
import { memIo, tempDir } from './helpers.js';

const feed = (lines: object[]) =>
  Readable.from([`${lines.map((l) => JSON.stringify(l)).join('\n')}\n`]);

describe('overfull mcp', () => {
  it('prints help', async () => {
    const io = memIo(tempDir());
    expect(await mcpCommand(['--help'], io, main, feed([]))).toBe(0);
    expect(io.stdoutText()).toContain('Usage: overfull mcp');
  });

  it('rejects a stray argument and a missing --cwd folder', async () => {
    const io = memIo(tempDir());
    await expect(mcpCommand(['extra'], io, main, feed([]))).rejects.toThrow(UsageError);
    await expect(mcpCommand(['--cwd', 'nope'], io, main, feed([]))).rejects.toThrow(
      /not a directory/,
    );
  });

  it('serves initialize and tools/list, and says which project folder it uses', async () => {
    const root = tempDir();
    writeFileSync(join(root, 'overfull.yml'), 'main: main.tex\n');
    const sub = join(root, 'sections');
    mkdirSync(sub);
    const io = memIo(sub);
    const code = await mcpCommand(
      [],
      io,
      main,
      feed([
        {
          jsonrpc: '2.0',
          id: 1,
          method: 'initialize',
          params: { protocolVersion: '2025-11-25', capabilities: {} },
        },
        { jsonrpc: '2.0', id: 2, method: 'tools/list' },
      ]),
    );
    expect(code).toBe(0);
    expect(io.stderrText()).toContain('using');
    const replies = io
      .stdoutText()
      .trim()
      .split('\n')
      .map((l) => JSON.parse(l));
    expect(replies).toHaveLength(2);
    const names = replies[1].result.tools.map((t: { name: string }) => t.name);
    expect(names).toContain('check');
    expect(names).not.toContain('build');
  });

  it('adds the build tool only with --allow-build', async () => {
    const io = memIo(tempDir());
    await mcpCommand(
      ['--allow-build'],
      io,
      main,
      feed([
        {
          jsonrpc: '2.0',
          id: 1,
          method: 'initialize',
          params: { protocolVersion: '2025-11-25', capabilities: {} },
        },
        { jsonrpc: '2.0', id: 2, method: 'tools/list' },
      ]),
    );
    const reply = JSON.parse(io.stdoutText().trim().split('\n')[1] as string);
    expect(reply.result.tools.map((t: { name: string }) => t.name)).toContain('build');
  });
});
