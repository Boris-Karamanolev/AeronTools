/** Runs `run` for the setting `key`, after the call already in flight for it, if there is one. */
export type Latest<T> = (key: string, run: () => Promise<T>) => Promise<T>;

/**
 * One call in flight per setting, then only the newest value, so writes reach the device in
 * order. A call that waited and was replaced settles with the result of the one that replaced it.
 *
 * It doesn't merge: a setting sent whole is built with pendingPatches.ts, which keeps the fields
 * still on their way.
 */
export function createLatestQueue<T>(): Latest<T> {
  const inFlight = new Map<string, Promise<T>>();
  const queued = new Map<
    string,
    { run: () => Promise<T>; waiters: Array<[(value: T) => void, (error: unknown) => void]> }
  >();

  const latest: Latest<T> = (key, run) => {
    if (!inFlight.has(key)) {
      const call = run().finally(() => {
        inFlight.delete(key);
        const next = queued.get(key);
        if (next) {
          queued.delete(key);
          latest(key, next.run).then(
            (value) => next.waiters.forEach(([resolve]) => resolve(value)),
            (error) => next.waiters.forEach(([, reject]) => reject(error))
          );
        }
      });
      inFlight.set(key, call);
      return call;
    }
    return new Promise((resolve, reject) => {
      const next = queued.get(key) ?? { run, waiters: [] };
      next.run = run;
      next.waiters.push([resolve, reject]);
      queued.set(key, next);
    });
  };
  return latest;
}
