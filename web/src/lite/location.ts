// The light entries' router: the address is the state, and a change of address
// tells every screen that reads it.
import { useMemo, useSyncExternalStore } from "react";

const listeners = new Set<() => void>();
const notify = () => {
  for (const listener of listeners) listener();
};
const onPop = () => {
  moved = true;
  notify();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  window.addEventListener("popstate", onPop);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) window.removeEventListener("popstate", onPop);
  };
};

let moved = false;
/** Whether the person has gone anywhere since the page loaded: a screen that follows a move takes the focus. */
export const hasMoved = () => moved;

/**
 * Go to an address of this entry. `replace` for a state the back button should not return to;
 * `within` for an answer that comes late: it moves only a person still at that address or below it.
 */
export function navigate(to: string, { replace = false, within }: { replace?: boolean; within?: string } = {}) {
  if (to === location.pathname + location.search) return;
  if (within !== undefined && location.pathname !== within && !location.pathname.startsWith(`${within}/`)) return;
  moved = true;
  if (replace) history.replaceState(null, "", to);
  else history.pushState(null, "", to);
  notify();
}

/** The address with one query parameter set, or removed with `null`. */
export function withQuery(name: string, value: string | null): string {
  const query = new URLSearchParams(location.search);
  if (value === null) query.delete(name);
  else query.set(name, value);
  const text = query.toString();
  return `${location.pathname}${text ? `?${text}` : ""}`;
}

/** Where the page is: its path and its query. */
export function useLocation(): { path: string; query: URLSearchParams } {
  const href = useSyncExternalStore(subscribe, () => location.pathname + location.search);
  return useMemo(() => {
    const [at = "/", search = ""] = href.split("?");
    return { path: at, query: new URLSearchParams(search) };
  }, [href]);
}
