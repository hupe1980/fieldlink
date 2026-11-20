import { createFileRoute } from "@tanstack/react-router";
import { acceptancesQuery, waitingCountQuery } from "../../api/money";
import { Abnahme } from "../../desk/abnahme/Abnahme";

/** `auswahl`: the selected jobs, comma-separated; `abnehmen`: the job whose „Abnehmen" dialog is open. */
export type AbnahmeSearch = { vorgemerkt?: 1 | undefined; auswahl?: string | undefined; abnehmen?: string | undefined };

export const Route = createFileRoute("/desk/abnahme")({
  validateSearch: (search: Record<string, unknown>): AbnahmeSearch => ({
    ...(search.vorgemerkt === 1 || search.vorgemerkt === "1" ? { vorgemerkt: 1 as const } : {}),
    ...(typeof search.auswahl === "string" && search.auswahl ? { auswahl: search.auswahl } : {}),
    ...(typeof search.abnehmen === "string" && search.abnehmen ? { abnehmen: search.abnehmen } : {}),
  }),
  loaderDeps: ({ search }) => ({ marked: search.vorgemerkt === 1 }),
  // The sentence above the list comes with it: arriving later, it would push the list down.
  loader: ({ context, deps }) =>
    context.me ? Promise.all([context.queryClient.ensureInfiniteQueryData(acceptancesQuery(deps.marked)), context.queryClient.ensureQueryData(waitingCountQuery)]) : null,
  component: Abnahme,
});
