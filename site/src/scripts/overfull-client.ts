/**
 * The page's side of the WebAssembly worker: `callWasm('checkAll', json)` runs that function
 * of crates/overfull-wasm in the worker and returns its answer. Outside a browser (the unit
 * tests) the module runs in this process instead.
 */
let worker: Worker | null = null;
let next = 0;
const pending = new Map<number, { resolve: (v: never) => void; reject: (e: Error) => void }>();

function start(): Worker {
  if (worker) return worker;
  const w = new Worker(new URL('./overfull.worker.ts', import.meta.url), { type: 'module' });
  w.onmessage = (e: MessageEvent<{ id: number; ok: boolean; value?: unknown; error?: string }>) => {
    const p = pending.get(e.data.id);
    if (!p) return;
    pending.delete(e.data.id);
    if (e.data.ok) p.resolve(e.data.value as never);
    else p.reject(new Error(e.data.error));
  };
  worker = w;
  return w;
}

/** Stops the worker and its running lookup; the next call starts a new one. */
export function stopWasm(): void {
  worker?.terminate();
  worker = null;
  for (const p of pending.values()) p.reject(new Error('stopped'));
  pending.clear();
}

export async function callWasm<T = string>(fn: string, ...args: unknown[]): Promise<T> {
  if (typeof Worker === 'undefined') {
    const inline = './overfull-inline.ts';
    const m = (await import(/* @vite-ignore */ inline)) as {
      run: (fn: string, args: unknown[]) => unknown;
    };
    return m.run(fn, args) as T;
  }
  const w = start();
  const id = ++next;
  return new Promise<T>((resolve, reject) => {
    pending.set(id, { resolve: resolve as (v: never) => void, reject });
    w.postMessage({ id, fn, args });
  });
}
