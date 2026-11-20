import { createFileRoute } from "@tanstack/react-router";
import { statementQuery } from "../../../api/money";
import { StatementPage } from "../../../desk/abrechnung/StatementPage";

export type StatementSearch = { zeile?: string | undefined; bezahlt?: 1 | undefined; antwort?: string | undefined };

export const Route = createFileRoute("/desk/abrechnung/$id")({
  validateSearch: (search: Record<string, unknown>): StatementSearch => ({
    ...(typeof search.zeile === "string" && search.zeile ? { zeile: search.zeile } : {}),
    ...(search.bezahlt === 1 || search.bezahlt === "1" ? { bezahlt: 1 as const } : {}),
    ...(typeof search.antwort === "string" && search.antwort ? { antwort: search.antwort } : {}),
  }),
  // A statement that does not exist is said on the page, not by the error screen.
  loader: ({ context, params }) => (context.me ? context.queryClient.prefetchQuery(statementQuery(params.id)) : null),
  component: StatementPage,
});
