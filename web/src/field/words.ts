// How Einsatz says a job, an address and a day.
import type { Schemas } from "../api/lite";
import { formatWeekday } from "../i18n/format";
import type { StatusKind } from "../ui/Status";

type Site = Pick<Schemas["FieldBuilding"], "street" | "house_number" | "addition" | "postcode" | "town" | "location_label">;

/** „Hauptstraße 12 a" */
export const streetLine = (site: Site) => [site.street, site.house_number, site.addition].filter(Boolean).join(" ");
/** „Hauptstraße 12 a · 48143 Musterstadt" */
export const addressLine = (site: Site) => site.location_label || [streetLine(site), [site.postcode, site.town].filter(Boolean).join(" ")].filter(Boolean).join(" · ");

/** The last four characters of a serial after „…": enough to tell the meters of a cellar apart. */
export const serialTail = (serial: string) => (serial.length > 8 ? `${serial.slice(0, 4)}…${serial.slice(-4)}` : serial);

export const JOB_KIND: Record<Schemas["FieldJob"]["state"], StatusKind> = { open: "neutral", started: "info", done: "done", failed: "critical" };

/** „Mi, 25.11." */
export const shortDay = (day: string) => formatWeekday(day).slice(0, -4);

/**
 * The address for the phone's map app: `geo:` on Android, `maps:` on an iPhone,
 * nothing elsewhere. It names a place to go to; where the phone is, is never asked.
 */
export function mapLink(site: Site): string | null {
  if (site.location_label || !site.street || !site.postcode || !site.town) return null;
  const query = encodeURIComponent(`${streetLine(site)}, ${site.postcode} ${site.town}`);
  const agent = navigator.userAgent;
  if (/Android/i.test(agent)) return `geo:0,0?q=${query}`;
  if (/iPhone|iPad|iPod/i.test(agent)) return `maps:?q=${query}`;
  return null;
}
