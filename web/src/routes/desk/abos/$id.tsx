import { createFileRoute } from "@tanstack/react-router";
import type { Schemas } from "../../../api/client";
import { subscriptionQuery } from "../../../api/queries";
import { Abo } from "../../../desk/subscriptions/Abo";

const STATES: readonly Schemas["DeliveryState"][] = ["delivered", "pending", "failed"];
export type AboSearch = { state?: Schemas["DeliveryState"] | undefined; zustellung?: string | undefined };

export const Route = createFileRoute("/desk/abos/$id")({
  validateSearch: (search: Record<string, unknown>): AboSearch => {
    const state = STATES.find((candidate) => candidate === search.state);
    return { ...(state ? { state } : {}), ...(typeof search.zustellung === "string" && search.zustellung ? { zustellung: search.zustellung } : {}) };
  },
  loader: ({ context, params }) => (context.me ? context.queryClient.ensureQueryData(subscriptionQuery(params.id)) : null),
  component: Abo,
});
