// What a light entry has read from the service, by key. A read that fails keeps
// what was read before: the screen says so and shows what it has.
import { useCallback, useEffect, useSyncExternalStore } from "react";

type Entry = { data?: unknown; error?: unknown; loading: boolean; stale: boolean };
export type Resource<T> = { data: T | undefined; error: unknown; loading: boolean; reload: () => Promise<void> };

const cache = new Map<string, Entry>();
const listeners = new Set<() => void>();
const notify = () => {
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const put = (key: string, entry: Entry) => {
  cache.set(key, entry);
  notify();
};

async function run<T>(key: string, load: () => Promise<T>) {
  const before = cache.get(key);
  if (before?.loading) return;
  put(key, { ...before, loading: true, stale: false });
  try {
    put(key, { data: await load(), loading: false, stale: false });
  } catch (error) {
    put(key, { ...cache.get(key), error, loading: false, stale: false });
  }
}

/** Read `key` once and again whenever it was invalidated; `null` reads nothing. */
export function useResource<T>(key: string | null, load: () => Promise<T>): Resource<T> {
  const entry = useSyncExternalStore(subscribe, () => (key ? cache.get(key) : undefined));
  const due = key !== null && (!entry || entry.stale) && !entry?.loading && !(entry?.error && !entry.stale);
  useEffect(() => {
    if (due && key) void run(key, load);
  });
  const reload = useCallback(() => (key ? run(key, load) : Promise.resolve()), [key, load]);
  return { data: entry?.data as T | undefined, error: entry?.error, loading: entry?.loading ?? key !== null, reload };
}

/** Put an answer where a read would have put it. */
export const setResource = (key: string, data: unknown) => put(key, { data, loading: false, stale: false });

/** What is known under a key, without reading. */
export const peekResource = <T,>(key: string): T | undefined => cache.get(key)?.data as T | undefined;

/** Mark what was read as outdated: every key, or those that start with `prefix`. It is read again when a screen shows it. */
export function invalidate(prefix = "") {
  for (const [key, entry] of cache) if (key.startsWith(prefix)) cache.set(key, { ...entry, stale: true });
  notify();
}

/** Forget everything; for a new credential and for tests. */
export function clearResources() {
  cache.clear();
  notify();
}
