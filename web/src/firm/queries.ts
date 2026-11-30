// Every read of the firm's workspace, with the firm's link as the credential.
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";
import { createLinkClient, linkKey } from "../api/link";
import { PHOTO_SMALL } from "../api/queries";
import type { FirmJob, Page } from "../api/contract";
import { call } from "../api/lite";

let refused = false;
const listeners = new Set<() => void>();
const setRefused = (next: boolean) => {
  if (refused === next) return;
  refused = next;
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The service refuses the link, or there is none: the workspace then shows that and nothing else. */
export const useLinkRefused = (): boolean => useSyncExternalStore(subscribe, () => refused, () => refused);

/** Before the workspace reads: a stored key is tried, none is refused without asking. */
export const admit = () => setRefused(!linkKey("firm"));

export const firmApi = createLinkClient("firm", () => setRefused(true));

export const firmHomeQuery = queryOptions({ queryKey: ["firm", "home"], queryFn: () => call(firmApi.GET("/api/v1/firm")) });

export const firmStreetsQuery = queryOptions({ queryKey: ["firm", "streets"], queryFn: () => call(firmApi.GET("/api/v1/firm/streets")) });

/** A street's jobs, all of them: the walk follows the cursor and stops after `PAGES` pages. */
const PAGES = 10;
export const streetJobsQuery = (postcode: string, street: string) =>
  queryOptions({
    queryKey: ["firm", "jobs", postcode, street],
    queryFn: async () => {
      const found: FirmJob[] = [];
      let cursor: string | null = null;
      for (let page = 0; page < PAGES; page += 1) {
        const batch: Page<FirmJob> = await call(firmApi.GET("/api/v1/firm/jobs", { params: { query: { postcode, street, limit: 500, ...(cursor ? { cursor } : {}) } } }));
        found.push(...batch.items);
        cursor = batch.next_cursor;
        if (!cursor) break;
      }
      return found;
    },
  });

export const siteJobsQuery = infiniteQueryOptions({
  queryKey: ["firm", "jobs", "site-only"],
  queryFn: ({ pageParam }) => call(firmApi.GET("/api/v1/firm/jobs", { params: { query: { site_only: true, limit: 100, ...(pageParam ? { cursor: pageParam } : {}) } } })),
  initialPageParam: null as string | null,
  getNextPageParam: (last) => last.next_cursor ?? null,
});

export const firmJobQuery = (id: string) =>
  queryOptions({ queryKey: ["firm", "job", id], queryFn: () => call(firmApi.GET("/api/v1/firm/jobs/{id}", { params: { path: { id } } })) });

export const firmPeopleQuery = queryOptions({ queryKey: ["firm", "people"], queryFn: () => call(firmApi.GET("/api/v1/firm/people")) });

/** A photo's small picture, read with the firm's link and kept in memory for the session. */
export const firmPhotoQuery = (job: string, digest: string) =>
  queryOptions({
    queryKey: ["firm", "photo", job, digest, PHOTO_SMALL],
    queryFn: () => call(firmApi.GET("/api/v1/firm/jobs/{id}/photos/{digest}", { params: { path: { id: job, digest }, query: { w: PHOTO_SMALL } }, parseAs: "blob" })),
    staleTime: Infinity,
    gcTime: Infinity,
  });
