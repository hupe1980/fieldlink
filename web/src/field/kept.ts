// What waits on the phone for the service: photos taken without a connection and
// visits finished without one. Each is kept in the Monteur's store until the
// service has answered it, and goes only after it did, or after the Monteur
// discarded it by name.
import { useCallback, useSyncExternalStore } from "react";
import type { Schemas } from "../api/lite";
import { deleteEntry, entries, keyOf, onNamespace, writeEntry } from "./store";

type Photo = Schemas["Photo"];

/** A photo on the phone. Its `photo` is what the phone measured, under the digest `local:<id>`. */
export type LocalPhoto = { id: string; job: string; visit: string; blob: Blob; photo: Photo; at: number; reason: string | null };

export type WaitState = "stored" | "sending" | "needs";
/** Why the service would not take a waiting visit: its sentence, and the sentences of its faults. */
export type Refusal = { detail: string; sentences: string[]; code: string };
/** A finished visit on the phone: what „Fertig" or „Geht nicht" froze, and where it stands. */
export type WaitingVisit = {
  visit: string;
  job: string;
  /** How the discard dialog and the day name the job. */
  label: string;
  kind: "submit" | "outcome";
  body: Record<string, unknown>;
  finished_at: string;
  queued_at: number;
  state: WaitState;
  refusal: Refusal | null;
};

/** The store would not take a photo: no space, or no store at all. */
export class StoreRefused extends Error {}

export const LOCAL = "local:";
export const isLocal = (digest: string | null | undefined): boolean => Boolean(digest?.startsWith(LOCAL));

const photos = new Map<string, LocalPhoto>();
const waits = new Map<string, WaitingVisit>();
let version = 0;
const listeners = new Set<() => void>();
const notify = () => {
  version += 1;
  for (const listener of listeners) listener();
};
export const subscribeKept = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

async function load() {
  const [storedPhotos, storedWaits] = await Promise.all([entries<LocalPhoto>("photo"), entries<WaitingVisit>("wait")]);
  photos.clear();
  waits.clear();
  for (const [id, photo] of storedPhotos) photos.set(id, photo);
  // A send cut off by a closed page is sent again.
  for (const [visit, wait] of storedWaits) waits.set(visit, wait.state === "sending" ? { ...wait, state: "stored" } : wait);
  notify();
}
onNamespace(load);

// ── Photos ───────────────────────────────────────────────────────────────────

/** Keep a photo on the phone; throws `StoreRefused` when the store will not take it. */
export async function keepPhoto(job: string, visit: string, blob: Blob, measured: Omit<Photo, "digest" | "created_at">): Promise<Photo> {
  const id = crypto.randomUUID();
  const kept: LocalPhoto = { id, job, visit, blob, at: Date.now(), reason: null, photo: { ...measured, digest: `${LOCAL}${id}`, created_at: new Date().toISOString() } };
  try {
    await writeEntry(keyOf("photo", id), kept);
  } catch (error) {
    throw new StoreRefused(String(error));
  }
  photos.set(id, kept);
  notify();
  return kept.photo;
}

/** The photos of a visit still on the phone. */
export const localPhotos = (visit: string): Photo[] => [...photos.values()].filter((photo) => photo.visit === visit).map((photo) => photo.photo);

/** Every photo on the phone, oldest first. */
export const allLocalPhotos = (): LocalPhoto[] => [...photos.values()].sort((a, b) => a.at - b.at);

/** The bytes of a photo on the phone, by its `local:` digest. */
export const localBlob = (digest: string): Blob | null => photos.get(digest.slice(LOCAL.length))?.blob ?? null;

/** The photo reached the service, or was discarded. */
export function dropPhoto(id: string) {
  photos.delete(id);
  void deleteEntry(keyOf("photo", id)).catch(() => undefined);
  notify();
}

/** The service would not take the photo: it waits for the Monteur, with the reason. */
export function refusePhoto(id: string, reason: string) {
  const photo = photos.get(id);
  if (!photo) return;
  const refused = { ...photo, reason };
  photos.set(id, refused);
  void writeEntry(keyOf("photo", id), refused).catch(() => undefined);
  notify();
}

// ── Waiting visits ───────────────────────────────────────────────────────────

/** Freeze a finished visit. A visit already waiting is replaced: the Monteur finished it again. */
export async function queueVisit(wait: Omit<WaitingVisit, "queued_at" | "state" | "refusal">): Promise<WaitingVisit> {
  const entry: WaitingVisit = { ...wait, queued_at: Date.now(), state: "stored", refusal: null };
  try {
    await writeEntry(keyOf("wait", wait.visit), entry);
  } catch (error) {
    throw new StoreRefused(String(error));
  }
  waits.set(wait.visit, entry);
  notify();
  return entry;
}

export function updateWait(visit: string, change: Partial<WaitingVisit>) {
  const wait = waits.get(visit);
  if (!wait) return;
  const next = { ...wait, ...change };
  waits.set(visit, next);
  void writeEntry(keyOf("wait", visit), next).catch(() => undefined);
  notify();
}

/** The service has the visit. */
export function dropWait(visit: string) {
  waits.delete(visit);
  void deleteEntry(keyOf("wait", visit)).catch(() => undefined);
  notify();
}

/** Every waiting visit, oldest first. */
export const allWaiting = (): WaitingVisit[] => [...waits.values()].sort((a, b) => a.queued_at - b.queued_at);

export const waitingFor = (visit: string | null | undefined): WaitingVisit | null => (visit ? (waits.get(visit) ?? null) : null);

/** A local photo's digest became the service's: the waiting bodies name it too. */
export function replaceInWaits(local: string, digest: string) {
  for (const wait of waits.values()) {
    const text = JSON.stringify(wait.body);
    if (text.includes(local)) updateWait(wait.visit, { body: JSON.parse(text.replaceAll(local, digest)) as Record<string, unknown> });
  }
}

/** The waiting visit of a visit, kept current. */
export function useWaitingFor(visit: string | null | undefined): WaitingVisit | null {
  const read = useCallback(() => waitingFor(visit), [visit]);
  return useSyncExternalStore(subscribeKept, read);
}

const NONE: Photo[] = [];
const cached = new Map<string, { version: number; list: Photo[] }>();
/** The photos of a visit still on the phone, kept current. */
export function useLocalPhotos(visit: string | null | undefined): Photo[] {
  const read = useCallback(() => {
    if (!visit) return NONE;
    const known = cached.get(visit);
    if (known?.version === version) return known.list;
    const list = localPhotos(visit);
    cached.set(visit, { version, list });
    return list;
  }, [visit]);
  return useSyncExternalStore(subscribeKept, read);
}

const arrived = new Set<string>();
/** The service took a waiting visit of this job while the page was open. */
export function markArrived(job: string) {
  arrived.add(job);
  notify();
}
export const hasArrived = (job: string): boolean => arrived.has(job);

/** The Monteur discarded a visit by name: its waiting end and its photos leave the phone. */
export function discardVisit(visit: string) {
  for (const photo of [...photos.values()]) if (photo.visit === visit) dropPhoto(photo.id);
  dropWait(visit);
}

/** The waiting visit of a job, kept current. */
export function useWaitingOfJob(job: string): WaitingVisit | null {
  const read = useCallback(() => [...waits.values()].find((wait) => wait.job === job) ?? null, [job]);
  return useSyncExternalStore(subscribeKept, read);
}

let listed: { version: number; list: WaitingVisit[] } = { version: -1, list: [] };
/** Every waiting visit, kept current. */
export function useAllWaiting(): WaitingVisit[] {
  return useSyncExternalStore(subscribeKept, () => {
    if (listed.version !== version) listed = { version, list: allWaiting() };
    return listed.list;
  });
}
