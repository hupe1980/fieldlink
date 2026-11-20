import { createFileRoute } from "@tanstack/react-router";
import type { Schemas } from "../../api/lite";
import { Street } from "../../firm/jobs/Street";

/** The chips of a street's table. A started job is shown with the assigned ones. */
export const STREET_STATES = ["open", "assigned", "done", "failed"] as const satisfies readonly Schemas["FirmJob"]["state"][];
export type StreetSearch = {
  state?: (typeof STREET_STATES)[number] | undefined;
  /** The job whose panel is open. */
  auftrag?: string | undefined;
  /** The sheet Zuteilen: `1` for the selection, `strasse` for the whole street. */
  zuteilen?: "1" | "strasse" | undefined;
};

export const Route = createFileRoute("/f/strasse/$postcode/$street")({
  validateSearch: (search: Record<string, unknown>): StreetSearch => {
    const state = STREET_STATES.find((candidate) => candidate === search.state);
    return {
      ...(state ? { state } : {}),
      ...(typeof search.auftrag === "string" && search.auftrag ? { auftrag: search.auftrag } : {}),
      ...(search.zuteilen === 1 || search.zuteilen === "1" ? { zuteilen: "1" as const } : search.zuteilen === "strasse" ? { zuteilen: "strasse" as const } : {}),
    };
  },
  component: Street,
});
