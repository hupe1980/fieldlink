// Who uses Einsatz: whoever holds a Monteur's link. The key comes in with the
// address once; a refused key ends the session and the page says so.
import { useSyncExternalStore } from "react";
import { createLinkClient, linkKey, takeLinkKey } from "../api/link";

let invalid = false;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The client of this Monteur. A `401` forgets the key and shows „Link ungültig". */
export const api = createLinkClient("monteur", () => {
  invalid = true;
  for (const listener of listeners) listener();
});

/** Take the key out of the address, if it holds one. Called once, before the first read. Whether it is another key than the one held. */
export function enter(): boolean {
  const before = linkKey("monteur");
  if (!takeLinkKey("monteur")) return false;
  invalid = false;
  return linkKey("monteur") !== before;
}

/** Whether there is no key that the service takes. */
export const useInvalid = (): boolean => useSyncExternalStore(subscribe, () => invalid || linkKey("monteur") === null);
