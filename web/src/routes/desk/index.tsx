import { createFileRoute } from "@tanstack/react-router";
import { inboxQuery } from "../../api/queries";
import { Inbox } from "../../desk/inbox/Inbox";

export const Route = createFileRoute("/desk/")({
  loader: ({ context }) => (context.me ? context.queryClient.ensureQueryData(inboxQuery) : null),
  component: Inbox,
});
