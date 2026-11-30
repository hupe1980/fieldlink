import type { Schemas } from "../api/lite";
import { formatDate } from "../i18n/format";
import { useT } from "./i18n";

type Job = NonNullable<Schemas["Offer"]["jobs"]>[number];
const byNumber = new Intl.Collator("de-DE", { numeric: true });

/** The jobs of a taken Paket, a section per street, house numbers in the order of the street. */
function byStreet(jobs: readonly Job[]): { key: string; street: string; place: string; jobs: Job[] }[] {
  const streets = new Map<string, { key: string; street: string; place: string; jobs: Job[] }>();
  for (const job of jobs) {
    const key = job.location_label ? `site:${job.location_label}` : `${job.postcode} ${job.street}`;
    const entry = streets.get(key) ?? { key, street: job.location_label ?? job.street ?? "", place: [job.postcode, job.town].filter(Boolean).join(" "), jobs: [] };
    entry.jobs.push(job);
    streets.set(key, entry);
  }
  return [...streets.values()]
    .sort((a, b) => byNumber.compare(a.key, b.key))
    .map((entry) => ({ ...entry, jobs: entry.jobs.sort((a, b) => byNumber.compare(a.house_number ?? a.reference, b.house_number ?? b.reference)) }));
}

/** The addresses of a taken Paket: a section per street. */
export function TakenJobs({ jobs }: { jobs: readonly Job[] }) {
  const t = useT();
  return (
    <>
      {byStreet(jobs).map((street) => (
        <section key={street.key} className="street-jobs" aria-label={street.street}>
          <h2>
            {street.street}
            <small>{[street.place, street.jobs.length].filter(Boolean).join(" · ")}</small>
          </h2>
          <ul>
            {street.jobs.map((job) => (
              <li key={job.reference}>
                {job.house_number ? <span className="hn">{[job.house_number, job.addition].filter(Boolean).join(" ")}</span> : null}
                <span>
                  {job.customer_name ?? job.reference}
                  <span className="meta block">
                    {[job.serial ? t("offer.meter", { serial: job.serial }) : null, t("offer.dueBy", { date: formatDate(job.due) })].filter(Boolean).join(" · ")}
                  </span>
                </span>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </>
  );
}
