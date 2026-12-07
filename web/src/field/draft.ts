// What a Monteur has entered for a visit that is still open. The camera app
// can push the page out of memory, so every change is written to the phone's
// store at once and read back before the first screen. It is dropped when the
// service has the visit's end, or when the Monteur discards it.
import { useCallback, useSyncExternalStore } from "react";
import { deleteEntry, entries, keyOf, onNamespace, writeEntry } from "./store";

export type Kept = { reason: string; note: string | null };
export type CaptureDraft =
  | { kind: "scan"; value: string; entered: "scanned" | "typed" }
  /** Each register's reading as it was typed, comma and all. */
  | { kind: "reading"; values: Record<string, string> }
  /** `digest` is the service's, or `local:<id>` for a photo still on the phone. */
  | { kind: "photo"; digest: string; kept: Kept | null }
  | { kind: "choice"; option: string }
  | { kind: "text"; value: string }
  | { kind: "opaque"; value: string };
export type OutcomeDraft = { outcome: string | null; reason: string | null; note: string; photo: string | null };
export type Draft = { captures: Record<string, CaptureDraft>; outcome: OutcomeDraft };

const EMPTY: Draft = { captures: {}, outcome: { outcome: null, reason: null, note: "", photo: null } };

const drafts = new Map<string, Draft>();
const listeners = new Set<() => void>();
const notify = () => {
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

const complete = (stored: Partial<Draft>): Draft => ({ captures: stored.captures ?? {}, outcome: { ...EMPTY.outcome, ...stored.outcome } });

/** The namespace's drafts, read into memory. */
async function load() {
  const stored = await entries<Partial<Draft>>("draft");
  drafts.clear();
  for (const [visit, draft] of stored) drafts.set(visit, complete(draft));
  notify();
}
onNamespace(load);

/** The draft of a visit, or the empty one. */
export const readDraft = (visit: string): Draft => drafts.get(visit) ?? EMPTY;

function write(visit: string, draft: Draft) {
  drafts.set(visit, draft);
  // Without a store the draft lives as long as the page.
  void writeEntry(keyOf("draft", visit), draft).catch(() => undefined);
  notify();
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

/** A photo still on the phone reached the service: every draft names its digest instead. */
export function replacePhoto(local: string, digest: string) {
  for (const [visit, draft] of drafts) {
    const captures = Object.fromEntries(Object.entries(draft.captures).map(([id, value]) => [id, value.kind === "photo" && value.digest === local ? { ...value, digest } : value]));
    const photo = draft.outcome.photo === local ? digest : draft.outcome.photo;
    if (JSON.stringify(captures) !== JSON.stringify(draft.captures) || photo !== draft.outcome.photo) write(visit, { captures, outcome: { ...draft.outcome, photo } });
  }
}

/** The visit has ended or was discarded: its draft is gone. */
export function dropDraft(visit: string) {
  drafts.delete(visit);
  void deleteEntry(keyOf("draft", visit)).catch(() => undefined);
  notify();
}

/** Forget what this page holds in memory and read the store again, as a reload does; for tests. */
export const forgetDrafts = () => load();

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
