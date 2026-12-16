/**
 * The WebAssembly build of Overfull, in a worker. Reference lookups are blocking requests
 * (a synchronous XMLHttpRequest, allowed in a worker), so the Rust code can ask the network
 * the way the command line does while the page stays responsive.
 */
import init, * as wasm from '../wasm/overfull_wasm.js';
import wasmUrl from '../wasm/overfull_wasm_bg.wasm?url';

type Scope = {
  overfullSyncGet: (
    url: string,
    accept: string,
    headers: string,
    firstByteMs: number,
    totalMs: number,
  ) => string;
  overfullNow: () => number;
  overfullSleep: (ms: number) => void;
  onmessage: ((e: MessageEvent) => void) | null;
  postMessage: (message: unknown) => void;
};
const scope = self as unknown as Scope;

scope.overfullNow = () => Date.now();
scope.overfullSleep = (ms) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    /* wait: a worker has nothing else to do, and Atomics.wait needs cross-origin isolation */
  }
};
scope.overfullSyncGet = (url, accept, headers, _firstByteMs, totalMs) => {
  const request = new XMLHttpRequest();
  try {
    request.open('GET', url, false);
    request.timeout = totalMs;
    request.setRequestHeader('Accept', accept);
    for (const [name, value] of JSON.parse(headers) as [string, string][]) {
      request.setRequestHeader(name, value);
    }
    request.send();
  } catch (err) {
    const name = err instanceof Error ? err.name : '';
    return JSON.stringify({
      error: name === 'TimeoutError' ? 'timeout-total' : 'network',
      message: err instanceof Error ? err.message : String(err),
    });
  }
  if (request.status === 0) {
    return JSON.stringify({ error: 'network', message: 'the request failed' });
  }
  return JSON.stringify({
    status: request.status,
    body: request.responseText,
    contentType: request.getResponseHeader('content-type') ?? '',
    retryAfter: request.getResponseHeader('retry-after'),
  });
};

const ready = init({ module_or_path: wasmUrl });
const exported = wasm as unknown as Record<string, (...args: unknown[]) => unknown>;

scope.onmessage = async (e: MessageEvent<{ id: number; fn: string; args: unknown[] }>) => {
  // A dedicated worker only hears from the page that created it, so there is no origin to check.
  if (e.origin !== '' || e.source !== null) return;
  const { id, fn, args } = e.data;
  try {
    await ready;
    const call = exported[fn];
    if (typeof call !== 'function') throw new Error(`no such function: ${fn}`);
    scope.postMessage({ id, ok: true, value: call(...args) });
  } catch (err) {
    scope.postMessage({ id, ok: false, error: err instanceof Error ? err.message : String(err) });
  }
};
