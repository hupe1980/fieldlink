import { createFileRoute } from "@tanstack/react-router";
import { FirmAkte } from "../../ui/akte/FirmAkte";

export const Route = createFileRoute("/f/akte/$id")({ component: FirmAkte });
