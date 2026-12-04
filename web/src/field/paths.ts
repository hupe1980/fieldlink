// Einsatz's addresses, in one place.
import { path } from "../lite/route";

export const ROUTES = {
  day: "/einsatz",
  job: "/einsatz/auftrag/:id",
  outcome: "/einsatz/auftrag/:id/geht-nicht",
  outcomePhoto: "/einsatz/auftrag/:id/geht-nicht/foto",
  done: "/einsatz/auftrag/:id/fertig",
  capture: "/einsatz/auftrag/:id/:step/:capture",
} as const;

export const dayPath = (day?: string | null) => (day ? `/einsatz?tag=${encodeURIComponent(day)}` : "/einsatz");
export const jobPath = (id: string) => path("einsatz", "auftrag", id);
export const capturePath = (id: string, step: string, capture: string) => path("einsatz", "auftrag", id, step, capture);
export const outcomePath = (id: string) => path("einsatz", "auftrag", id, "geht-nicht");
export const outcomePhotoPath = (id: string) => path("einsatz", "auftrag", id, "geht-nicht", "foto");
export const donePath = (id: string) => path("einsatz", "auftrag", id, "fertig");
