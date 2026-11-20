import { createFileRoute } from "@tanstack/react-router";
import { akteQuery } from "../../../api/money";
import { DeskAkte } from "../../../ui/akte/DeskAkte";

export const Route = createFileRoute("/desk/auftraege/$id_/akte")({
  loader: ({ context, params }) => (context.me ? context.queryClient.prefetchQuery(akteQuery(params.id)) : null),
  component: DeskAkte,
});
