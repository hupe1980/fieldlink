import { createFileRoute } from "@tanstack/react-router";
import { recordQuery } from "../../../api/money";
import { DeskRecord } from "../../../ui/record/DeskRecord";

export const Route = createFileRoute("/desk/auftraege/$id_/akte")({
  loader: ({ context, params }) => (context.me ? context.queryClient.prefetchQuery(recordQuery(params.id)) : null),
  component: DeskRecord,
});
