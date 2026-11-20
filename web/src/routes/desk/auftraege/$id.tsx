import { createFileRoute } from "@tanstack/react-router";
import { jobQuery, whyQuery } from "../../../api/queries";
import { JobPage } from "../../../desk/jobs/JobPage";

/** The dialogs of a job's page: „Abnehmen", „Mangel melden", and the earlier result that is open. */
export type JobSearch = { abnehmen?: 1 | undefined; mangel?: 1 | undefined; ergebnis?: string | undefined };

export const Route = createFileRoute("/desk/auftraege/$id")({
  validateSearch: (search: Record<string, unknown>): JobSearch => ({
    ...(search.abnehmen === 1 || search.abnehmen === "1" ? { abnehmen: 1 as const } : {}),
    ...(search.mangel === 1 || search.mangel === "1" ? { mangel: 1 as const } : {}),
    ...(typeof search.ergebnis === "string" && search.ergebnis ? { ergebnis: search.ergebnis } : {}),
  }),
  // The sentence of why it is where it is comes with the job: arriving later, it would push the page down.
  loader: ({ context, params }) =>
    context.me ? Promise.all([context.queryClient.ensureQueryData(jobQuery(params.id)), context.queryClient.prefetchQuery(whyQuery(params.id))]).then(([job]) => job) : null,
  component: JobPage,
});
