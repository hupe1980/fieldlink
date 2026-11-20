import { createFileRoute } from "@tanstack/react-router";
import { paketeQuery } from "../../../api/queries";
import { Pakete } from "../../../desk/pakete/Pakete";

export const Route = createFileRoute("/desk/pakete/")({
  loader: ({ context }) => (context.me ? context.queryClient.ensureQueryData(paketeQuery) : null),
  component: Pakete,
});
