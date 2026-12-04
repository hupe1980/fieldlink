// What a Monteur has entered for a visit that is still open. The camera app
// can push the page out of memory, so every change is written to the tab's
// storage at once and read back after a reload. It is dropped when the visit ends.
// This is no outbox: nothing here is sent later by itself.
import { useCallback, useSyncExternalStore } from "react";

export type Kept = { reason: string; note: string | null };
export type CaptureDraft =
  | { kind: "scan"; value: string; entered: "scanned" | "typed" }
  /** Each register's reading as it was typed, comma and all. */
  | { kind: "reading"; values: Record<string, string> }
  | { kind: "photo"; digest: string; kept: Kept | null }
  | { kind: "choice"; option: string }
  | { kind: "text"; value: string }
  | { kind: "opaque"; value: string };
export type OutcomeDraft = { outcome: string | null; reason: string | null; note: string; photo: string | null };
export type Draft = { captures: Record<string, CaptureDraft>; outcome: OutcomeDraft };

const PREFIX = "fieldlink.visit.";
const EMPTY: Draft = { captures: {}, outcome: { outcome: null, reason: null, note: "", photo: null } };

const storage = (): Storage | null => {
  try {
    return sessionStorage;
  } catch {
    return null;
  }
};

const drafts = new Map<string, Draft>();
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The draft of a visit: from this page's memory, else from the tab's storage, else empty. */
export function readDraft(visit: string): Draft {
  const known = drafts.get(visit);
  if (known) return known;
  let draft = EMPTY;
  try {
    const stored = storage()?.getItem(PREFIX + visit);
    if (stored) {
      const parsed = JSON.parse(stored) as Partial<Draft>;
      draft = { captures: parsed.captures ?? {}, outcome: { ...EMPTY.outcome, ...parsed.outcome } };
    }
  } catch {
    /* an unreadable draft is an empty one */
  }
  drafts.set(visit, draft);
  return draft;
}

function write(visit: string, draft: Draft) {
  drafts.set(visit, draft);
  try {
    storage()?.setItem(PREFIX + visit, JSON.stringify(draft));
  } catch {
    /* without storage the draft lives as long as the page */
  }
  for (const listener of listeners) listener();
}

/** Set one capture's value, or remove it with `null`. */
export function setCapture(visit: string, capture: string, value: CaptureDraft | null) {
  const draft = readDraft(visit);
  const captures = { ...draft.captures };
  if (value) captures[capture] = value;
  else delete captures[capture];
  write(visit, { ...draft, captures });
}

/** Change what is entered for „Geht nicht". */
export function setOutcome(visit: string, change: Partial<OutcomeDraft>) {
  const draft = readDraft(visit);
  write(visit, { ...draft, outcome: { ...draft.outcome, ...change } });
}

/** The visit has ended: its draft is gone from the page and from the tab's storage. */
export function dropDraft(visit: string) {
  drafts.delete(visit);
  try {
    storage()?.removeItem(PREFIX + visit);
  } catch {
    /* nothing to remove */
  }
  for (const listener of listeners) listener();
}

/** Forget what this page holds in memory, as a reload does; for tests. */
export const forgetDrafts = () => drafts.clear();

/** The draft of a visit, kept current; of no visit, the empty draft. */
export function useDraft(visit: string | null | undefined): Draft {
  const read = useCallback(() => (visit ? readDraft(visit) : EMPTY), [visit]);
  return useSyncExternalStore(subscribe, read);
}

/** Whether this reference meets the same UTF-8 and character limits as the domain. */
export const validText = (value: string) =>
  /\P{White_Space}/u.test(value) && !/\p{Cc}/u.test(value) && new TextEncoder().encode(value).length <= 80;

// ── Readings ─────────────────────────────────────────────────────────────────

/** A reading as the service takes it: the typed comma is a dot. */
export const toDecimal = (typed: string): string => typed.trim().replace(",", ".");

export type ReadingFault = "characters" | "digits" | null;

/** Why a typed reading will not do: other characters than digits and one comma, or too many digits. */
export function readingFault(typed: string): ReadingFault {
  const value = toDecimal(typed);
  if (value === "") return null;
  if (!/^\d+(\.\d+)?$/.test(value)) return "characters";
  return /^\d{1,12}(\.\d{1,3})?$/.test(value) ? null : "digits";
}
