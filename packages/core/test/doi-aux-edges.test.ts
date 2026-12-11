import { describe, expect, it } from 'vitest';
import { type HttpClient, SourceUnavailableError } from '../src/refs/http.js';
import { fetchDoiBibtex, resolveDoi } from '../src/refs/sources/doi.js';
import { parseAuxLabels } from '../src/venue/aux-file.js';

function stub(status: number, body = ''): HttpClient {
  return { get: async () => ({ status, body }) } as unknown as HttpClient;
}

describe('resolveDoi status handling', () => {
  it('404 and 410 mean the DOI does not exist', async () => {
    expect(await resolveDoi(stub(404), '10.1/x')).toEqual({ kind: 'missing' });
    expect(await resolveDoi(stub(410), '10.1/x')).toEqual({ kind: 'missing' });
  });
  it('406 and 204 mean no machine-readable metadata', async () => {
    expect(await resolveDoi(stub(406), '10.1/x')).toEqual({ kind: 'no-metadata' });
    expect(await resolveDoi(stub(204), '10.1/x')).toEqual({ kind: 'no-metadata' });
  });
  it('a server error is a source outage, not a missing DOI', async () => {
    await expect(resolveDoi(stub(503), '10.1/x')).rejects.toBeInstanceOf(SourceUnavailableError);
  });
  it('unparseable or non-object bodies are no-metadata', async () => {
    expect(await resolveDoi(stub(200, '<html>'), '10.1/x')).toEqual({ kind: 'no-metadata' });
    expect(await resolveDoi(stub(200, '[1]'), '10.1/x')).toEqual({ kind: 'no-metadata' });
    expect(await resolveDoi(stub(200, 'null'), '10.1/x')).toEqual({ kind: 'no-metadata' });
  });
  it('fills in the DOI when the record has none', async () => {
    const r = await resolveDoi(
      stub(200, JSON.stringify({ title: 'T', type: 'article-journal' })),
      '10.1/x',
    );
    if (r.kind === 'found') expect(r.record.doi).toBe('10.1/x');
  });
});

describe('fetchDoiBibtex', () => {
  it('returns BibTeX only for a 200 that starts with @', async () => {
    expect(await fetchDoiBibtex(stub(200, '\n@article{a}'), '10.1/x')).toContain('@article');
    expect(await fetchDoiBibtex(stub(200, '<html>'), '10.1/x')).toBeNull();
    expect(await fetchDoiBibtex(stub(404, '@article{a}'), '10.1/x')).toBeNull();
  });
  it('swallows a source outage but rethrows other errors', async () => {
    const down = {
      get: async () => {
        throw new SourceUnavailableError('doi.org', 'down');
      },
    } as unknown as HttpClient;
    expect(await fetchDoiBibtex(down, '10.1/x')).toBeNull();
    const bug = {
      get: async () => {
        throw new TypeError('bug');
      },
    } as unknown as HttpClient;
    await expect(fetchDoiBibtex(bug, '10.1/x')).rejects.toThrow('bug');
  });
});

describe('parseAuxLabels malformed input', () => {
  it('skips labels with no body or fewer than two fields, keeps later good ones', () => {
    const aux = [
      '\\newlabel{a}',
      '\\newlabel{b}{{1}}',
      '\\newlabel{c}{}',
      '\\newlabel{d}{{3.2}{9}{Title}{section.3}{}}',
      '\\newlabel{e}{{\\relax 4}{\\protect ix}}',
    ].join('\n');
    const labels = parseAuxLabels(aux);
    expect([...labels.keys()]).toEqual(['d', 'e']);
    expect(labels.get('d')).toEqual({ ref: '3.2', page: '9' });
    expect(labels.get('e')).toEqual({ ref: '4', page: 'ix' });
  });
  it('stops at an unterminated body without throwing', () => {
    expect(parseAuxLabels('\\newlabel{x}{{1}{2').size).toBe(0);
  });
});
