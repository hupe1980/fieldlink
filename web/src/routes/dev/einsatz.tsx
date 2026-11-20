import { createFileRoute } from "@tanstack/react-router";
import { Phone } from "../../dev/Phone";

export const Route = createFileRoute("/dev/einsatz")({ component: Phone });
