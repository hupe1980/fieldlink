// A link is the credential of a firm's office and of a Monteur. Its key arrives
// in the address's fragment, which no server ever sees; the page keeps it, takes
// it out of the address and sends it as a bearer token and nowhere else.
import { createLiteClient } from "./lite";

export type LinkKind = "firm" | "monteur";

const STORE: Record<LinkKind, string> = { firm: "fieldlink.firm", monteur: "fieldlink.monteur" };
const SHAPE: Record<LinkKind, RegExp> = { firm: /^flf_[A-Za-z0-9_-]{43}$/, monteur: /^flm_[A-Za-z0-9_-]{43}$/ };

const storage = (): Storage | null => {
  try {
    return localStorage;
  } catch {
    return null;
  }
};

/** The stored key of a kind, or `null`. */
export const linkKey = (kind: LinkKind): string | null => storage()?.getItem(STORE[kind]) ?? null;

/** Forget the key: the service refused it. */
export const dropLinkKey = (kind: LinkKind) => storage()?.removeItem(STORE[kind]);

/**
 * If the address's fragment is a key of this kind, store it and replace the address
 * by the one without it, so the key is in no history entry and no copied address.
 * Any other fragment is left alone. Returns whether a key was taken.
 */
export function takeLinkKey(kind: LinkKind): boolean {
  const fragment = location.hash.slice(1);
  if (!SHAPE[kind].test(fragment)) return false;
  storage()?.setItem(STORE[kind], fragment);
  history.replaceState(history.state, "", location.pathname + location.search);
  return true;
}

/** A client that sends the stored key of a kind. A `401` forgets the key, then tells the page. */
export const createLinkClient = (kind: LinkKind, onUnauthorised: () => void) =>
  createLiteClient(
    () => linkKey(kind),
    () => {
      dropLinkKey(kind);
      onUnauthorised();
    },
  );
