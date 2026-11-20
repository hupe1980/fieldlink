import { createFileRoute } from "@tanstack/react-router";
import { FirmStatement } from "../../../firm/abrechnung/FirmStatement";

export type FirmStatementSearch = { zeile?: string | undefined; widerspruch?: string | undefined };

export const Route = createFileRoute("/f/abrechnung/$id")({
  validateSearch: (search: Record<string, unknown>): FirmStatementSearch => ({
    ...(typeof search.zeile === "string" && search.zeile ? { zeile: search.zeile } : {}),
    ...(typeof search.widerspruch === "string" && search.widerspruch ? { widerspruch: search.widerspruch } : {}),
  }),
  component: FirmStatement,
});
