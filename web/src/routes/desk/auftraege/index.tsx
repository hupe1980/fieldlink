import { createFileRoute } from "@tanstack/react-router";
import type { JobState } from "../../../api/contract";
import { Jobs } from "../../../desk/jobs/Jobs";

const STATES: readonly JobState[] = ["created", "offered", "placed", "unplaced", "cancelled", "submitted", "accepted", "settled", "failed"];
export type JobsSearch = { q?: string | undefined; state?: JobState | undefined; covered?: false | undefined; package?: string | undefined; marked?: true | undefined };

export const Route = createFileRoute("/desk/auftraege/")({
  validateSearch: (search: Record<string, unknown>): JobsSearch => {
    const state = STATES.find((candidate) => candidate === search.state);
    return {
      ...(typeof search.q === "string" && search.q ? { q: search.q } : typeof search.q === "number" ? { q: String(search.q) } : {}),
      ...(state ? { state } : {}),
      ...(search.covered === false || search.covered === "false" ? { covered: false as const } : {}),
      ...(typeof search.package === "string" && search.package ? { package: search.package } : {}),
      ...(search.marked === true || search.marked === "true" ? { marked: true as const } : {}),
    };
  },
  component: Jobs,
});
