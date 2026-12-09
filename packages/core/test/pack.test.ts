import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  type PackOptions,
  type PackWarningInput,
  packWarnings,
  parseFls,
  planPack,
  stripComments,
} from '../src/index.js';

const golden = JSON.parse(
  readFileSync(
    fileURLToPath(new URL('../../../tests/golden/pack/pack.json', import.meta.url)),
    'utf8',
  ),
) as {
  fls: { name: string; text: string; expected: ReturnType<typeof parseFls> }[];
  plan: { name: string; options: PackOptions; expected: ReturnType<typeof planPack> }[];
  strip: { name: string; input: string; expected: string }[];
  warnings: { name: string; input: PackWarningInput; expected: ReturnType<typeof packWarnings> }[];
};

describe('pack golden fixtures (shared with the Rust port)', () => {
  for (const c of golden.fls)
    it(`parseFls: ${c.name}`, () => expect(parseFls(c.text)).toEqual(c.expected));
  for (const c of golden.plan)
    it(`planPack: ${c.name}`, () => expect(planPack(c.options)).toEqual(c.expected));
  for (const c of golden.strip)
    it(`stripComments: ${c.name}`, () => expect(stripComments(c.input)).toBe(c.expected));
});

describe('packWarnings (golden)', () => {
  for (const c of golden.warnings)
    it(c.name, () => expect(packWarnings(c.input)).toEqual(c.expected));
});

describe('stripComments', () => {
  it('is idempotent', () => {
    for (const c of golden.strip)
      expect(stripComments(stripComments(c.input))).toBe(stripComments(c.input));
  });
  it('keeps escaped percent signs', () => {
    expect(stripComments('50\\% of it % secret')).toBe('50\\% of it%');
  });
});
