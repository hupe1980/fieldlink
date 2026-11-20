import { createFileRoute } from "@tanstack/react-router";
import { arrivalQuery } from "../../api/queries";
import { Import } from "../../desk/import/Import";

export type ImportSearch = { arrival?: string; step?: "check" | "done" };

export const Route = createFileRoute("/desk/import")({
  validateSearch: (search: Record<string, unknown>): ImportSearch => ({
    ...(typeof search.arrival === "string" && search.arrival ? { arrival: search.arrival } : {}),
    ...(search.step === "check" || search.step === "done" ? { step: search.step } : {}),
  }),
  loaderDeps: ({ search }) => ({ arrival: search.arrival }),
  loader: ({ context, deps }) => (context.me && deps.arrival ? context.queryClient.ensureQueryData(arrivalQuery(deps.arrival)) : null),
  component: Import,
});
