import { createFileRoute } from "@tanstack/react-router";
import { FirmStatements } from "../../../firm/abrechnung/FirmStatements";

export const Route = createFileRoute("/f/abrechnung/")({ component: FirmStatements });
