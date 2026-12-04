// Every read of the service, as query options shared by screens and loaders.
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { api, call, type Schemas } from "./client";
import type { JobState } from "./contract";
import { openSession } from "./session";

export const sessionQuery = queryOptions({ queryKey: ["session"], queryFn: openSession, staleTime: 60_000 });

export const inboxQuery = queryOptions({ queryKey: ["inbox"], queryFn: () => call(api.GET("/api/v1/inbox")) });

export const packagesQuery = queryOptions({ queryKey: ["packages"], queryFn: () => call(api.GET("/api/v1/packages")) });

export const packageQuery = (id: string) =>
  queryOptions({ queryKey: ["packages", id], queryFn: () => call(api.GET("/api/v1/packages/{id}", { params: { path: { id } } })) });

/** A Paket's events, oldest first, read by its subject page after page. */
export const packageEventsQuery = (id: string) =>
  queryOptions({
    queryKey: ["packages", id, "events"],
    queryFn: async () => {
      const found: Schemas["Event"][] = [];
      let after: number | undefined;
      for (;;) {
        const batch = await call(api.GET("/api/v1/events", { params: { query: { subject: id, ...(after === undefined ? {} : { after }), limit: 500 } } }));
        found.push(...batch.items);
        if (batch.items.length < 500) return found;
        after = batch.next;
      }
    },
  });

export type JobFilter = { q?: string | undefined; state?: JobState | undefined; covered?: boolean | undefined; package?: string | undefined; marked?: boolean | undefined };

export const jobsQuery = (filter: JobFilter) =>
  infiniteQueryOptions({
    queryKey: ["jobs", filter],
    queryFn: ({ pageParam }) =>
      call(
        api.GET("/api/v1/jobs", {
          params: {
            query: {
              ...(filter.q ? { q: filter.q } : {}),
              ...(filter.state ? { state: filter.state } : {}),
              ...(filter.covered === undefined ? {} : { covered: filter.covered }),
              ...(filter.package ? { package: filter.package } : {}),
              ...(filter.marked ? { marked: true } : {}),
              ...(pageParam ? { cursor: pageParam } : {}),
              limit: 50,
            },
          },
        }),
      ),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor ?? null,
  });

export const jobQuery = (id: string) =>
  queryOptions({ queryKey: ["jobs", "one", id], queryFn: () => call(api.GET("/api/v1/jobs/{id}", { params: { path: { id } } })) });

export const whyQuery = (id: string) =>
  queryOptions({ queryKey: ["jobs", "one", id, "why"], queryFn: () => call(api.GET("/api/v1/jobs/{id}/why", { params: { path: { id } } })) });

export const arrivalQuery = (id: string) =>
  queryOptions({ queryKey: ["arrivals", id], queryFn: () => call(api.GET("/api/v1/arrivals/{id}", { params: { path: { id } } })) });

/** The check changes nothing on the service, so it is read like a resource. */
export const checkQuery = (id: string) =>
  queryOptions({
    queryKey: ["arrivals", id, "check"],
    queryFn: () => call(api.POST("/api/v1/arrivals/{id}/check", { params: { path: { id } } })),
    staleTime: 0,
    gcTime: 0,
  });

export const offerQuery = (key: string) =>
  queryOptions({ queryKey: ["offers", key], queryFn: () => call(api.GET("/api/v1/offers/{key}", { params: { path: { key } } })) });

export const clockQuery = queryOptions({ queryKey: ["dev", "clock"], queryFn: () => call(api.GET("/api/v1/dev/clock")) });

export const mailListQuery = queryOptions({ queryKey: ["dev", "mail"], queryFn: () => call(api.GET("/api/v1/dev/mail")) });

export const mailQuery = (id: string) =>
  queryOptions({ queryKey: ["dev", "mail", id], queryFn: () => call(api.GET("/api/v1/dev/mail/{id}", { params: { path: { id } } })) });

/** The result document as the service stored it. */
export const resultQuery = (id: string) =>
  queryOptions({ queryKey: ["jobs", "one", id, "result"], queryFn: () => call(api.GET("/api/v1/jobs/{id}/result", { params: { path: { id } } })) });

/** A photo of a job's visit, fetched with the coordinator's token. */
/** The width of the smaller picture the service makes of a photo. */
export const PHOTO_SMALL = 480;

/** A photo of a job's visits, small or whole, kept in memory for the session; the wire still says `no-store`. */
export const jobPhotoQuery = (id: string, digest: string, small: boolean) =>
  queryOptions({
    queryKey: ["photo", id, digest, small ? PHOTO_SMALL : "full"],
    queryFn: () => call(api.GET("/api/v1/jobs/{id}/photos/{digest}", { params: { path: { id, digest }, query: small ? { w: PHOTO_SMALL } : {} }, parseAs: "blob" })),
    staleTime: Infinity,
    gcTime: Infinity,
  });

export const subscriptionsQuery = queryOptions({ queryKey: ["subscriptions"], queryFn: () => call(api.GET("/api/v1/subscriptions")) });

export const subscriptionQuery = (id: string) =>
  queryOptions({ queryKey: ["subscriptions", id], queryFn: () => call(api.GET("/api/v1/subscriptions/{id}", { params: { path: { id } } })) });

/** A subscription's deliveries, newest first. */
export const deliveriesQuery = (id: string, state: Schemas["DeliveryState"] | undefined) =>
  infiniteQueryOptions({
    queryKey: ["subscriptions", id, "deliveries", state ?? null],
    queryFn: ({ pageParam }) =>
      call(api.GET("/api/v1/subscriptions/{id}/deliveries", { params: { path: { id }, query: { ...(state ? { state } : {}), ...(pageParam ? { cursor: pageParam } : {}), limit: 50 } } })),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor ?? null,
  });

export const deliveryQuery = (id: string, delivery: string) =>
  queryOptions({
    queryKey: ["subscriptions", id, "deliveries", "one", delivery],
    queryFn: () => call(api.GET("/api/v1/subscriptions/{id}/deliveries/{delivery_id}", { params: { path: { id, delivery_id: delivery } } })),
  });

export const sinkQuery = queryOptions({ queryKey: ["dev", "sink"], queryFn: () => call(api.GET("/api/v1/dev/sink")) });
