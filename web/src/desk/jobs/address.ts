import type { T } from "../../i18n";
import { formatDate } from "../../i18n/format";

type Place = {
  location_label?: string | null;
  street?: string | null;
  house_number?: string | null;
  addition?: string | null;
  postcode?: string | null;
  town?: string | null;
  erased_at?: string | null;
};

/** A job's place for the Desk: the site's label, the erasure, or the address. */
export function placeOf(job: Place, t: T): string {
  if (job.location_label) return job.location_label;
  if (job.erased_at) return t("jobs.erased", { day: formatDate(job.erased_at) });
  if (!job.street) return "—";
  const house = [job.house_number, job.addition].filter(Boolean).join(" ");
  return `${job.street} ${house}, ${[job.postcode, job.town].filter(Boolean).join(" ")}`;
}
