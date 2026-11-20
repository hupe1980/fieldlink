import { createFileRoute } from "@tanstack/react-router";
import { sessionQuery } from "../api/queries";
import { DevFrame } from "../dev/DevFrame";

export const Route = createFileRoute("/dev")({
  beforeLoad: async ({ context }) => ({ me: await context.queryClient.ensureQueryData(sessionQuery) }),
  component: DevFrame,
});
