// Every request Einsatz makes, and where what it read is kept.
import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";
import type { Rework } from "../api/contract";
import { call, type Schemas } from "../api/lite";
import { invalidate, peekResource, setResource, useResource, type Resource } from "../lite/resource";
import { isLocal, localBlob, useLocalPhotos } from "./kept";
import { answered, connectionLost, isOffline } from "./net";
import { noteClock } from "./clock";
import { api } from "./session";
import { identify, keyOf, readEntry, writeEntry } from "./store";

export type Home = Schemas["FieldHome"];
/** The earliest day and the rework band a job carries beside the generated shape. */
type Extra = { not_before: string | null; rework: Rework | null };
export type Job = Schemas["FieldJob"] & Extra;
export type JobDetail = Schemas["FieldJobDetail"] & Extra;
export type Day = Omit<Schemas["FieldDay"], "buildings"> & { buildings: (Omit<Schemas["FieldBuilding"], "jobs"> & { jobs: Job[] })[] };
export type Photo = Schemas["Photo"];
export type Ended = Schemas["VisitEnded"];

const jobKey = (id: string) => `field:job:${id}`;

// ── Reads kept on the phone ──────────────────────────────────────────────────

type Stored<T> = { at: number; value: T };
const stale = new Map<string, number>();
let staleVersion = 0;
const staleListeners = new Set<() => void>();
const staleChanged = () => {
  staleVersion += 1;
  for (const listener of staleListeners) listener();
};

/** Since when the oldest read on the screen is the phone's copy; `null` while every read is the service's. */
export function useStaleSince(): number | null {
  useSyncExternalStore(
    (listener) => {
      staleListeners.add(listener);
      return () => staleListeners.delete(listener);
    },
    () => staleVersion,
  );
  return stale.size > 0 ? Math.min(...stale.values()) : null;
}

/** Read again everything that was the phone's copy. */
export function refreshStale() {
  for (const key of stale.keys()) invalidate(key);
}

/**
 * A read that keeps its last answer in the Monteur's store and answers from there
 * when the service cannot be reached. `first` runs on a fresh answer before it is kept.
 */
function kept<T>(key: string, load: () => Promise<T>, first?: (value: T) => Promise<void>): () => Promise<T> {
  return async () => {
    try {
      const value = await load();
      await first?.(value);
      if (stale.delete(key)) staleChanged();
      void writeEntry(keyOf("read", key), { at: Date.now(), value } satisfies Stored<T>).catch(() => undefined);
      return value;
    } catch (error) {
      if (!isOffline(error)) throw error;
      const stored = await readEntry<Stored<T>>(keyOf("read", key));
      if (!stored) throw error;
      stale.set(key, stored.at);
      staleChanged();
      return stored.value;
    }
  };
}

/** A read whose failure for want of a connection, with no copy on the phone, raises the band and is read again from it. */
function useRead<T>(key: string | null, load: () => Promise<T>, first?: (value: T) => Promise<void>): Resource<T> {
  const wrapped = useMemo(() => (key ? kept(key, load, first) : load), [key, load, first]);
  const resource = useResource(key, wrapped);
  const { error, reload } = resource;
  useEffect(() => {
    if (isOffline(error)) connectionLost(() => void reload());
  }, [error, reload]);
  return resource;
}

/** The home names the Monteur: his namespace opens before the answer is kept. */
const whose = (home: Home) => {
  noteClock(home.clock.now);
  return identify(home.monteur);
};

export const useHome = () =>
  useRead(
    "field:home",
    useCallback(() => answered(call(api.GET("/api/v1/field"))), []),
    whose,
  );

export const useDay = (day: string | null) =>
  useRead(
    day ? `field:day:${day}` : null,
    useCallback(() => answered(call(api.GET("/api/v1/field/jobs", { params: { query: day ? { day } : {} } })).then((read) => read as Day)), [day]),
  );

export const useSerials = (wanted: boolean) =>
  useRead(
    wanted ? "field:serials" : null,
    useCallback(() => answered(call(api.GET("/api/v1/field/serials"))), []),
  );

/** A job, with the photos of its open visit that are still on the phone among its photos. */
export function useJob(id: string): Resource<JobDetail> {
  const resource = useRead(
    jobKey(id),
    useCallback(() => answered(call(api.GET("/api/v1/field/jobs/{id}", { params: { path: { id } } })).then((read) => read as JobDetail)), [id]),
  );
  const local = useLocalPhotos(resource.data?.visit?.id);
  const data = useMemo(() => (resource.data && local.length > 0 ? { ...resource.data, photos: [...resource.data.photos, ...local] } : resource.data), [resource.data, local]);
  return { ...resource, data };
}

/** The catalogue sources of a version. A version never changes, so it is read once. */
export const useCatalog = (version: string | null) =>
  useRead(
    version ? `catalog:${version}` : null,
    useCallback(() => answered(call(api.GET("/api/v1/field/catalogs/{version}", { params: { path: { version: version ?? "" } } }))), [version]),
  );

/** Everything that lists jobs is outdated: a visit began or ended. */
const jobsChanged = () => invalidate("field:");

export async function startVisit(job: string): Promise<Schemas["Visit"]> {
  const visit = await answered(call(api.POST("/api/v1/field/jobs/{id}/visit", { params: { path: { id: job } }, body: {} })));
  jobsChanged();
  return visit;
}

/** Send a picture. The answer is the service's verdict; it joins the job's photos at once. */
export async function uploadPhoto(job: string, visit: string, capture: string, picture: Blob, signal?: AbortSignal): Promise<Photo> {
  const photo = await answered(
    call(
      api.PUT("/api/v1/field/visits/{id}/photos/{photo}", {
        params: { path: { id: visit, photo: capture } },
        ...(signal ? { signal } : {}),
        // The generated client types a binary body as text; the bytes go out as they are.
        body: picture as unknown as string,
        bodySerializer: (body) => body as unknown as Blob,
        headers: { "content-type": "image/jpeg" },
      }),
    ),
  );
  const known = peekResource<JobDetail>(jobKey(job));
  if (known && !known.photos.some((held) => held.digest === photo.digest)) setResource(jobKey(job), { ...known, photos: [...known.photos, photo] });
  return photo;
}

/** A photo of the open visit: from the phone while it is there, else fetched with the link's key; `small` asks for the service's 480-pixel picture. */
export const photoBytes = (visit: string, digest: string, small = false): Promise<Blob> => {
  const local = isLocal(digest) ? localBlob(digest) : null;
  return local ? Promise.resolve(local) : fetchPhoto(visit, digest, small);
};

const fetchPhoto = (visit: string, digest: string, small: boolean): Promise<Blob> =>
  call(api.GET("/api/v1/field/visits/{id}/photos/{photo}", { params: { path: { id: visit, photo: digest }, query: small ? { w: 480 } : {} }, parseAs: "blob" })) as unknown as Promise<Blob>;

const ENDED = "fieldlink.ended.";
/** What the service said when a visit ended, kept for this tab: the finished screen survives a reload. */
export function lastEnded(job: string): Ended | null {
  try {
    const stored = sessionStorage.getItem(ENDED + job);
    return stored ? (JSON.parse(stored) as Ended) : null;
  } catch {
    return null;
  }
}
export function remember(job: string, ended: Ended) {
  try {
    sessionStorage.setItem(ENDED + job, JSON.stringify(ended));
  } catch {
    /* the finished screen then shows the job's state only */
  }
  jobsChanged();
}

export async function submitVisit(job: string, visit: string, body: Schemas["SubmitVisit"]): Promise<Ended> {
  const ended = await answered(call(api.POST("/api/v1/field/visits/{id}/submit", { params: { path: { id: visit } }, body })));
  remember(job, ended);
  return ended;
}

export async function endVisit(job: string, visit: string, body: Schemas["OutcomeInput"]): Promise<Ended> {
  const ended = await answered(call(api.POST("/api/v1/field/visits/{id}/outcome", { params: { path: { id: visit } }, body })));
  remember(job, ended);
  return ended;
}

export async function abandonVisit(visit: string): Promise<void> {
  await answered(call(api.POST("/api/v1/field/visits/{id}/abandon", { params: { path: { id: visit } }, body: {} })));
  jobsChanged();
}
