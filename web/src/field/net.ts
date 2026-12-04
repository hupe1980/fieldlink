// Einsatz needs the network and says so when it is gone. A request without an
// answer raises the band; „Erneut versuchen" runs what failed again; the next
// answer of any kind takes the band away. Nothing is queued and nothing is cleared.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { ApiProblem } from "../api/problem";

let lost = false;
const waiting = new Set<() => void>();
const listeners = new Set<() => void>();
const notify = () => {
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export const isOffline = (error: unknown): boolean => error instanceof ApiProblem && error.code === "offline";

/** A request got no answer; `again` repeats it when the person asks. */
export function connectionLost(again: () => void) {
  waiting.add(again);
  if (!lost) {
    lost = true;
    notify();
  }
}

/** The service answered: the band goes. */
export function connectionBack() {
  waiting.clear();
  if (lost) {
    lost = false;
    notify();
  }
}

/** Run everything that failed for want of a connection once more. */
export function retryAll() {
  const again = [...waiting];
  waiting.clear();
  for (const run of again) run();
}

export const useConnectionLost = (): boolean => useSyncExternalStore(subscribe, () => lost);

/** Await a request: an answer of any kind takes the band away. */
export async function answered<T>(request: Promise<T>): Promise<T> {
  try {
    const result = await request;
    connectionBack();
    return result;
  } catch (error) {
    if (!isOffline(error)) connectionBack();
    throw error;
  }
}

/**
 * Something the person asks for that needs the service. While it runs, `pending`
 * is true; a refusal is kept in `error` for the screen to state; a lost
 * connection raises the band, which runs the same thing again.
 */
export function useAction() {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const run = useCallback(async (action: () => Promise<void>): Promise<void> => {
    setPending(true);
    setError(null);
    try {
      await action();
    } catch (problem) {
      if (isOffline(problem)) connectionLost(() => void run(action));
      else setError(problem);
    } finally {
      if (live.current) setPending(false);
    }
  }, []);
  return { pending, error, run, clear: useCallback(() => setError(null), []) };
}
