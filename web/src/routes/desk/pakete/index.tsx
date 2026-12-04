import { createFileRoute } from "@tanstack/react-router";
import { packagesQuery } from "../../../api/queries";
import { Packages } from "../../../desk/packages/Packages";

export const Route = createFileRoute("/desk/pakete/")({
  loader: ({ context }) => (context.me ? context.queryClient.ensureQueryData(packagesQuery) : null),
  component: Packages,
});
