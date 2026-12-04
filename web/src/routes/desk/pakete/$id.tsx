import { createFileRoute } from "@tanstack/react-router";
import { packageQuery } from "../../../api/queries";
import { PackagePage } from "../../../desk/packages/PackagePage";

export const Route = createFileRoute("/desk/pakete/$id")({
  loader: ({ context, params }) => (context.me ? context.queryClient.ensureQueryData(packageQuery(params.id)) : null),
  component: PackagePage,
});
