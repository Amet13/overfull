/**
 * action.yml and the Action sources must agree: an input that is declared but never read is a
 * silent no-op for users, and an output that is declared but never set is always empty.
 */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
const action = parse(read('../../../action.yml')) as {
  inputs: Record<string, { description?: string }>;
  outputs: Record<string, { description?: string }>;
};
const inputsSrc = read('../../../action/src/inputs.ts');
const mainSrc = read('../../../action/src/main.ts');

describe('action.yml metadata', () => {
  it('reads every declared input', () => {
    const unread = Object.keys(action.inputs).filter((name) => !inputsSrc.includes(`'${name}'`));
    expect(unread).toEqual([]);
  });

  it('sets every declared output', () => {
    const unset = Object.keys(action.outputs).filter(
      (name) => !mainSrc.includes(`setOutput('${name}'`),
    );
    expect(unset).toEqual([]);
  });

  it('describes every input and output', () => {
    const blank = [...Object.entries(action.inputs), ...Object.entries(action.outputs)]
      .filter(([, v]) => !v.description?.trim())
      .map(([k]) => k);
    expect(blank).toEqual([]);
  });
});
