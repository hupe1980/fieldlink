import { createFileRoute } from "@tanstack/react-router";
import { mailListQuery } from "../../api/queries";
import { Outbox } from "../../dev/Outbox";

export type MailSearch = { id?: string };

export const Route = createFileRoute("/dev/mail")({
  validateSearch: (search: Record<string, unknown>): MailSearch => (typeof search.id === "string" && search.id ? { id: search.id } : {}),
  loader: ({ context }) => (context.me?.development ? context.queryClient.ensureQueryData(mailListQuery) : null),
  component: Outbox,
});
