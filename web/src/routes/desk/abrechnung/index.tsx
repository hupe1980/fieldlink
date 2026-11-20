import { createFileRoute } from "@tanstack/react-router";
import type { StatementState } from "../../../api/contract";
import { Statements } from "../../../desk/abrechnung/Statements";

export const STATEMENT_STATES = ["open", "review", "sealed", "paid"] as const satisfies readonly StatementState[];
export type StatementsSearch = { firma?: string | undefined; status?: StatementState | undefined };

export const Route = createFileRoute("/desk/abrechnung/")({
  validateSearch: (search: Record<string, unknown>): StatementsSearch => {
    const status = STATEMENT_STATES.find((candidate) => candidate === search.status);
    return { ...(typeof search.firma === "string" && search.firma ? { firma: search.firma } : {}), ...(status ? { status } : {}) };
  },
  component: Statements,
});
