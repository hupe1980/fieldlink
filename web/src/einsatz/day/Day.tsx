import { useEffect, useState } from "react";
import { markDevelopment } from "../../api/development";
import { formatDate, formatWeekday } from "../../i18n/format";
import { Button } from "../../lite/Button";
import { Link } from "../../lite/Link";
import { Field } from "../../lite/Field";
import { navigate, useLocation, withQuery } from "../../lite/location";
import { Status } from "../../ui/Status";
import { loadDomain } from "../domain";
import { Frame, Waiting } from "../Frame";
import { useT } from "../i18n";
import { dayPath, jobPath } from "../paths";
import { Problem } from "../Problem";
import { useDay, useHome, type Home } from "../queries";
import { addressLine, JOB_SHAPE, mapLink, serialTail, shortDay } from "../words";
import { Scanner } from "./Scanner";

/** The day by building: what is his today, the meters of a cellar together, and the scan that opens any of them. */
export function Day() {
  const home = useHome();
  if (!home.data) return home.error ? <DayFailed error={home.error} /> : <Waiting />;
  return <DayOf home={home.data} />;
}

function DayFailed({ error }: { error: unknown }) {
  const t = useT();
  return (
    <Frame where={t("einsatz.name")} heading={t("einsatz.day.title")}>
      <Problem error={error} />
    </Frame>
  );
}

function DayOf({ home }: { home: Home }) {
  const t = useT();
  const { query } = useLocation();
  const shown = query.get("tag") ?? home.today;
  const day = useDay(shown);
  const [reference, setReference] = useState("");
  const buildings = day.data?.buildings ?? [];
  const matching = buildings.map((building) => ({
    ...building,
    jobs: building.jobs.filter((job) => job.reference.includes(reference)),
  })).filter((building) => building.jobs.length > 0);
  const hasSerial = buildings.some((building) => building.jobs.some((job) => job.serial));
  const scanning = hasSerial && query.get("scannen") === "1";
  const first = home.person.name.split(" ")[0] ?? home.person.name;
  const others = home.days.filter((other) => other.day !== shown);

  // The development line shows wherever the service says it runs in development mode.
  useEffect(() => markDevelopment(home.development), [home.development]);

  // The domain module is fetched once the day is on the screen: the first screen does not wait for it.
  const ready = Boolean(day.data);
  useEffect(() => {
    if (ready) void loadDomain().catch(() => undefined);
  }, [ready]);

  return (
    <Frame
      where={`${formatWeekday(shown)} · ${home.firm.name}`}
      heading={t("einsatz.day.title")}
      actions={hasSerial && (
        <Button variant="primary" large onClick={() => navigate(withQuery("scannen", "1"))}>
          {t("einsatz.day.scan")}
        </Button>
      )}
    >
      <p className="e-lead">{t("einsatz.day.hello", { name: first })}</p>
      <Problem error={day.error} />
      {buildings.length > 0 ? (
        <Field type="search" label={t("einsatz.day.search")} value={reference} onChange={setReference}
          autoCapitalize="none" autoCorrect="off" spellCheck={false} />
      ) : null}
      {!day.data ? (
        day.error ? null : (
          <div className="stack gap-4 mt-4" aria-busy="true" aria-label={t("app.loading")}>
            <span className="skeleton" />
            <span className="skeleton" />
          </div>
        )
      ) : day.data.buildings.length === 0 ? (
        <p className="e-empty">{t(shown === home.today ? "einsatz.day.empty" : "einsatz.day.emptyOther")}</p>
      ) : matching.length === 0 ? (
        <p className="e-empty" role="status">{t("einsatz.day.noMatch")}</p>
      ) : (
        matching.map((building) => {
          const address = addressLine(building);
          const open = building.jobs.filter((job) => job.state === "open" || job.state === "started").length;
          const map = mapLink(building);
          const id = `building-${building.jobs[0]?.id}`;
          return (
            <section key={id} className="e-building" aria-labelledby={id}>
              <h2 id={id}>
                {map ? (
                  <a href={map} aria-label={t("einsatz.day.map", { address })}>
                    {address}
                  </a>
                ) : (
                  <span>{address}</span>
                )}
                <small className="num">{open > 0 ? t("einsatz.day.open", { count: open }) : t("einsatz.day.allDone")}</small>
              </h2>
              <ul aria-label={t("einsatz.day.jobs", { address })}>
                {building.jobs.map((job) => (
                  <li key={job.id}>
                    <Link to={jobPath(job.id)} className="e-job">
                      <Status kind={JOB_SHAPE[job.state]}>
                        <span className="sr-only">{job.state_label}</span>
                      </Status>
                      {job.serial ? (
                        <span className="e-serial" aria-label={t("einsatz.day.meter", { serial: job.serial })}>
                          {serialTail(job.serial)}
                        </span>
                      ) : (
                        <span className="e-reference">{t("einsatz.day.reference", { reference: job.reference })}</span>
                      )}
                      <span className="e-name">{job.customer_name || job.job_type_name}</span>
                      <span className="e-state" aria-hidden="true">
                        {job.state_label}
                      </span>
                      {job.rework || (job.not_before && job.not_before.slice(0, 10) > shown) ? (
                        <span className="e-extra">
                          {job.rework ? <span className="e-chip-rework">{t("einsatz.day.rework")}</span> : null}
                          {job.not_before && job.not_before.slice(0, 10) > shown ? <span className="num">{t("einsatz.day.notBefore", { date: formatDate(job.not_before) })}</span> : null}
                        </span>
                      ) : null}
                    </Link>
                  </li>
                ))}
              </ul>
            </section>
          );
        })
      )}
      {others.length > 0 || shown !== home.today ? (
        <nav className="e-days" aria-label={t("einsatz.day.other")}>
          <h2>{t("einsatz.day.other")}</h2>
          <ul>
            {shown !== home.today ? (
              <li>
                <Link to={dayPath()} className="e-chip">
                  {t("einsatz.day.today")}
                </Link>
              </li>
            ) : null}
            {others
              .filter((other) => other.day !== home.today)
              .map((other) => (
                <li key={other.day}>
                  <Link to={dayPath(other.day)} className="e-chip num">{`${shortDay(other.day)} (${other.open})`}</Link>
                </li>
              ))}
          </ul>
        </nav>
      ) : null}
      {scanning ? <Scanner home={home} today={day.data ?? null} onClose={() => navigate(withQuery("scannen", null), { replace: true })} /> : null}
    </Frame>
  );
}
