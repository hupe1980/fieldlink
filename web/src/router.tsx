import { QueryClient } from "@tanstack/react-query";
import { createRouter } from "@tanstack/react-router";
import { whenUnauthorised } from "./api/client";
import { ApiProblem } from "./api/problem";
import { sessionQuery } from "./api/queries";
import { routeTree } from "./routeTree.gen";
import { Failed, NotFound, Pending } from "./shell/fallbacks";

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 10_000,
      // A refusal is an answer, not a flake: never retry a 4xx.
      retry: (count, error) => !(error instanceof ApiProblem && error.status >= 400 && error.status < 500) && count < 2,
      refetchOnWindowFocus: false,
    },
  },
});

export const router = createRouter({
  routeTree,
  context: { queryClient },
  defaultPreload: "intent",
  defaultPreloadStaleTime: 0,
  // A screen appears with its data; a placeholder only when that takes long.
  defaultPendingMs: 400,
  defaultPendingMinMs: 300,
  scrollRestoration: true,
  defaultPendingComponent: Pending,
  defaultErrorComponent: Failed,
  defaultNotFoundComponent: NotFound,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

// A refused token ends the session: the Desk asks for a new one.
whenUnauthorised(() => {
  queryClient.setQueryData(sessionQuery.queryKey, null);
  void router.invalidate();
});
