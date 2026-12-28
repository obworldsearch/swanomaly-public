// A read kept in the memory of this server for a while: visitors share it, one request at a time renews it, and the last good answer is
// served while it is being renewed or when the source is silent.
export function remember<T>(ms: number, load: () => Promise<T>): () => Promise<T | null> {
  let value: T | null = null;
  let until = 0;
  let running: Promise<T | null> | null = null;
  return () => {
    if (Date.now() < until) return Promise.resolve(value);
    running ??= load()
      .then((v) => {
        value = v;
        until = Date.now() + ms;
        return v;
      })
      .catch(() => {
        // Try again in a moment, not at every request.
        until = Date.now() + Math.min(ms, 5_000);
        return value;
      })
      .finally(() => {
        running = null;
      });
    return value !== null ? Promise.resolve(value) : running;
  };
}

/** `remember` with one memory per key, for at most `most` keys (the oldest is dropped). */
export function rememberBy<T>(ms: number, most: number, load: (key: string) => Promise<T>): (key: string) => Promise<T | null> {
  const all = new Map<string, () => Promise<T | null>>();
  return (key) => {
    let f = all.get(key);
    if (!f) {
      if (all.size >= most) all.delete(all.keys().next().value!);
      f = remember(ms, () => load(key));
      all.set(key, f);
    }
    return f();
  };
}

/** Runs `job` over the items, `width` at a time; an item that fails gives null. */
export async function pooled<A, B>(items: readonly A[], width: number, job: (a: A) => Promise<B>): Promise<(B | null)[]> {
  const out: (B | null)[] = new Array<B | null>(items.length).fill(null);
  let next = 0;
  await Promise.all(
    Array.from({ length: Math.min(width, items.length) }, async () => {
      while (next < items.length) {
        const i = next++;
        out[i] = await job(items[i]!).catch(() => null);
      }
    }),
  );
  return out;
}
