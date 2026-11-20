import { createFileRoute } from "@tanstack/react-router";
import { subscriptionsQuery } from "../../../api/queries";
import { Abos } from "../../../desk/subscriptions/Abos";

export type AbosSearch = { neu?: 1 | undefined };

export const Route = createFileRoute("/desk/abos/")({
  validateSearch: (search: Record<string, unknown>): AbosSearch => (search.neu === 1 || search.neu === "1" ? { neu: 1 } : {}),
  loader: ({ context }) => (context.me ? context.queryClient.ensureQueryData(subscriptionsQuery) : null),
  component: Abos,
});
