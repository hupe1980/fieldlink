import { createFileRoute } from "@tanstack/react-router";
import { sessionQuery } from "../api/queries";
import { Desk } from "../shell/Desk";

export const Route = createFileRoute("/desk")({
  // Before any screen of the Desk reads: who is here. `null` asks for the token.
  beforeLoad: async ({ context }) => ({ me: await context.queryClient.ensureQueryData(sessionQuery) }),
  component: Desk,
});
