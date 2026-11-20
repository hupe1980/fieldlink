// Every request Einsatz makes, and where what it read is kept.
import { useCallback, useEffect } from "react";
import type { Rework } from "../api/contract";
import { call, type Schemas } from "../api/lite";
import { invalidate, peekResource, setResource, useResource, type Resource } from "../lite/resource";
import { answered, connectionLost, isOffline } from "./net";
import { api } from "./session";

export type Home = Schemas["EinsatzHome"];
/** The earliest day and the rework band a job carries beside the generated shape. */
type Extra = { not_before: string | null; rework: Rework | null };
export type Job = Schemas["EinsatzJob"] & Extra;
export type JobDetail = Schemas["EinsatzJobDetail"] & Extra;
export type Day = Omit<Schemas["EinsatzDay"], "buildings"> & { buildings: (Omit<Schemas["EinsatzBuilding"], "jobs"> & { jobs: Job[] })[] };
export type Photo = Schemas["Photo"];
export type Ended = Schemas["VisitEnded"];

const jobKey = (id: string) => `einsatz:job:${id}`;

/** A read whose failure for want of a connection raises the band, and is read again from it. */
function useRead<T>(key: string | null, load: () => Promise<T>): Resource<T> {
  const resource = useResource(key, load);
  const { error, reload } = resource;
  useEffect(() => {
    if (isOffline(error)) connectionLost(() => void reload());
  }, [error, reload]);
  return resource;
}

export const useHome = () =>
  useRead(
    "einsatz:home",
    useCallback(() => answered(call(api.GET("/api/v1/einsatz"))), []),
  );

export const useDay = (day: string | null) =>
  useRead(
    day ? `einsatz:day:${day}` : null,
    useCallback(() => answered(call(api.GET("/api/v1/einsatz/jobs", { params: { query: day ? { day } : {} } })).then((read) => read as Day)), [day]),
  );

export const useSerials = (wanted: boolean) =>
  useRead(
    wanted ? "einsatz:serials" : null,
    useCallback(() => answered(call(api.GET("/api/v1/einsatz/serials"))), []),
  );

export const useJob = (id: string) =>
  useRead(
    jobKey(id),
    useCallback(() => answered(call(api.GET("/api/v1/einsatz/jobs/{id}", { params: { path: { id } } })).then((read) => read as JobDetail)), [id]),
  );

/** The catalogue sources of a version. A version never changes, so it is read once. */
export const useCatalog = (version: string | null) =>
  useRead(
    version ? `catalog:${version}` : null,
    useCallback(() => answered(call(api.GET("/api/v1/einsatz/catalogs/{version}", { params: { path: { version: version ?? "" } } }))), [version]),
  );

/** Everything that lists jobs is outdated: a visit began or ended. */
const jobsChanged = () => invalidate("einsatz:");

export async function startVisit(job: string): Promise<Schemas["Visit"]> {
  const visit = await answered(call(api.POST("/api/v1/einsatz/jobs/{id}/visit", { params: { path: { id: job } }, body: {} })));
  jobsChanged();
  return visit;
}

/** Send a picture. The answer is the service's verdict; it joins the job's photos at once. */
export async function uploadPhoto(job: string, visit: string, capture: string, picture: Blob): Promise<Photo> {
  const photo = await answered(
    call(
      api.PUT("/api/v1/einsatz/visits/{id}/photos/{photo}", {
        params: { path: { id: visit, photo: capture } },
        // The generated client types a binary body as text; the bytes go out as they are.
        body: picture as unknown as string,
        bodySerializer: (body) => body as unknown as Blob,
        headers: { "content-type": "image/jpeg" },
      }),
    ),
  );
  const known = peekResource<JobDetail>(jobKey(job));
  if (known) setResource(jobKey(job), { ...known, photos: [...known.photos, photo] });
  return photo;
}

/** A photo of the open visit, fetched with the link's key; `small` asks for the service's 480-pixel picture. */
export const photoBytes = (visit: string, digest: string, small = false): Promise<Blob> =>
  call(api.GET("/api/v1/einsatz/visits/{id}/photos/{photo}", { params: { path: { id: visit, photo: digest }, query: small ? { w: 480 } : {} }, parseAs: "blob" })) as unknown as Promise<Blob>;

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
function remember(job: string, ended: Ended) {
  try {
    sessionStorage.setItem(ENDED + job, JSON.stringify(ended));
  } catch {
    /* the finished screen then shows the job's state only */
  }
  jobsChanged();
}

export async function submitVisit(job: string, visit: string, body: Schemas["SubmitVisit"]): Promise<Ended> {
  const ended = await answered(call(api.POST("/api/v1/einsatz/visits/{id}/submit", { params: { path: { id: visit } }, body })));
  remember(job, ended);
  return ended;
}

export async function endVisit(job: string, visit: string, body: Schemas["OutcomeInput"]): Promise<Ended> {
  const ended = await answered(call(api.POST("/api/v1/einsatz/visits/{id}/outcome", { params: { path: { id: visit } }, body })));
  remember(job, ended);
  return ended;
}

export async function abandonVisit(visit: string): Promise<void> {
  await answered(call(api.POST("/api/v1/einsatz/visits/{id}/abandon", { params: { path: { id: visit } }, body: {} })));
  jobsChanged();
}
