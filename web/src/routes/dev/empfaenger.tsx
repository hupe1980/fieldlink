import { createFileRoute } from "@tanstack/react-router";
import { sinkQuery } from "../../api/queries";
import { Sink } from "../../dev/Sink";

export const Route = createFileRoute("/dev/empfaenger")({
  loader: ({ context }) => (context.me?.development ? context.queryClient.ensureQueryData({ ...sinkQuery, staleTime: 0 }) : null),
  component: Sink,
});
