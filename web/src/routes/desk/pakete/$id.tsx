import { createFileRoute } from "@tanstack/react-router";
import { paketQuery } from "../../../api/queries";
import { PaketPage } from "../../../desk/pakete/PaketPage";

export const Route = createFileRoute("/desk/pakete/$id")({
  loader: ({ context, params }) => (context.me ? context.queryClient.ensureQueryData(paketQuery(params.id)) : null),
  component: PaketPage,
});
