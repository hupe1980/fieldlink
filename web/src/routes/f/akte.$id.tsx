import { createFileRoute } from "@tanstack/react-router";
import { FirmRecord } from "../../ui/record/FirmRecord";

export const Route = createFileRoute("/f/akte/$id")({ component: FirmRecord });
