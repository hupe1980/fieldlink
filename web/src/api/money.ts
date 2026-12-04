// The Desk's reads of acceptance, statements and the Akte, as query options.
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { api, call } from "./client";
import type { StatementSummary } from "./contract";

/** Jobs waiting for acceptance, marked first; `marked` keeps only those. */
export const acceptancesQuery = (marked: boolean) =>
  infiniteQueryOptions({
    queryKey: ["acceptances", marked],
    queryFn: ({ pageParam }) =>
      call(api.GET("/api/v1/acceptances", { params: { query: { limit: 100, ...(marked ? { marked: true } : {}), ...(pageParam ? { cursor: pageParam } : {}) } } })),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor ?? null,
  });

/** How many jobs wait and how many of them are marked, over every page: Abnahme's sentence and the rail's badge. */
export const waitingCountQuery = queryOptions({
  queryKey: ["acceptances", "counts"],
  queryFn: async () => {
    const { total, marked } = await call(api.GET("/api/v1/acceptances", { params: { query: { limit: 1 } } }));
    return { total, marked };
  },
});

export type StatementFilter = { firm?: string | undefined; state?: StatementSummary["state"] | undefined };

export const statementsQuery = (filter: StatementFilter) =>
  infiniteQueryOptions({
    queryKey: ["statements", filter],
    queryFn: ({ pageParam }) =>
      call(
        api.GET("/api/v1/statements", {
          params: { query: { limit: 100, ...(filter.firm ? { firm: filter.firm } : {}), ...(filter.state ? { state: filter.state } : {}), ...(pageParam ? { cursor: pageParam } : {}) } },
        }),
      ),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor ?? null,
  });

export const statementQuery = (id: string) =>
  queryOptions({ queryKey: ["statements", "one", id], queryFn: () => call(api.GET("/api/v1/statements/{id}", { params: { path: { id } } })) });

export const statementLinesQuery = (id: string) =>
  infiniteQueryOptions({
    queryKey: ["statements", "one", id, "lines"],
    queryFn: ({ pageParam }) => call(api.GET("/api/v1/statements/{id}/lines", { params: { path: { id }, query: { limit: 100, ...(pageParam ? { cursor: pageParam } : {}) } } })),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor ?? null,
  });

export const recordQuery = (id: string) => queryOptions({ queryKey: ["record", id], queryFn: () => call(api.GET("/api/v1/jobs/{id}/record", { params: { path: { id } } })) });

/** An earlier result of a job, by the visit that produced it. */
export const visitResultQuery = (id: string, visit: string) =>
  queryOptions({
    queryKey: ["jobs", "one", id, "results", visit],
    queryFn: () => call(api.GET("/api/v1/jobs/{id}/results/{visit_id}", { params: { path: { id, visit_id: visit } } })),
    staleTime: Infinity,
  });

