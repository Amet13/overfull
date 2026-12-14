// Preloaded into the Node.js CLI (`node --import`) by scripts/cli-differential-cite-build.mjs: in a
// test run (NODE_ENV=test) OVERFULL_TEST_RECORDINGS names comma-separated recording files
// (packages/core/test/fixtures/refs/http.json and friends), and `fetch` answers from them. The
// Rust binary honours the same variable, so both CLIs see the same offline indexes.

import { readFileSync } from 'node:fs';

const files = (process.env.OVERFULL_TEST_RECORDINGS || '').split(',').filter(Boolean);
if (process.env.NODE_ENV === 'test' && files.length) {
  const requests = {};
  // Unrecorded dblp SPARQL queries replay as unavailable (the default of the core test support).
  const hostFallbacks = { 'sparql.dblp.org': { status: 503, contentType: 'text/plain', body: '' } };
  for (const f of files) {
    const store = JSON.parse(readFileSync(f, 'utf8'));
    Object.assign(requests, store.requests);
    Object.assign(hostFallbacks, store.hostFallbacks);
  }
  const keyOf = (url, accept) => {
    const u = new URL(url);
    u.searchParams.delete('mailto');
    u.searchParams.delete('api_key');
    return `${accept} ${u.toString()}`;
  };
  globalThis.fetch = async (input, init) => {
    const url = String(input instanceof Request ? input.url : input);
    const accept = init?.headers?.Accept ?? '*/*';
    const key = keyOf(url, accept);
    const hit = requests[key] ?? hostFallbacks[new URL(url).host];
    if (!hit) {
      if (/[?&]id_list=[^&]*(?:,|%2C)/i.test(url)) return new Response('', { status: 400 });
      throw new TypeError(`fetch failed (no fixture for ${key})`);
    }
    const headers = { 'content-type': hit.contentType };
    if (hit.retryAfter) headers['retry-after'] = hit.retryAfter;
    return new Response(hit.status === 204 ? null : hit.body, { status: hit.status, headers });
  };
}
