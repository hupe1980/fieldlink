import { useQuery, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { jobQuery, packageQuery, whyQuery } from "../../api/queries";
import type { Schemas } from "../../api/client";
import { useT, type T } from "../../i18n";
import { formatAgreed, formatDate, formatDateTime, formatTime } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { shapes } from "../../ui/icons";
import { Page } from "../../ui/Page";
import { Status } from "../../ui/Status";
import { Timeline } from "../../ui/Timeline";
import { Answer } from "../Answer";
import { JOB_SHAPE, packageLine } from "../packages/package";
import { placeOf } from "./address";
import { AcceptDialog } from "./AcceptDialog";
import { ClientAppointment } from "./ClientAppointment";
import { Acceptance } from "./Acceptance";
import { Flags } from "./Flags";
import { HouseholdLink } from "./HouseholdLink";
import { Money } from "./Money";
import { ObjectSheet } from "./ObjectSheet";
import { ResultPanel } from "./ResultPanel";
import { Results } from "./Results";
import { Visits } from "./Visits";
import { WorkOrder } from "./WorkOrder";

const route = getRouteApi("/desk/auftraege/$id");

/** Who made a history entry, said quietly. */
function byLine(t: T, by: Schemas["By"]): string {
  if (by.kind === "coordinator") return by.name ? t("jobs.by.coordinator", { name: by.name }) : t("jobs.by.coordination");
  if (by.kind === "firm") return by.name ? t("jobs.by.firm", { name: by.name }) : "";
  return t(`jobs.by.${by.kind}`);
}

/** One job: its facts, whether its firm may on its due day, where it stands, its visits and result, and what happened. */
export function JobPage() {
  const t = useT();
  const { id } = route.useParams();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/desk/auftraege/$id" });
  const { data: job } = useSuspenseQuery(jobQuery(id));
  const [done, setDone] = useState<string>();
  const Yes = shapes.yes;
  const closeDialogs = () => void navigate({ search: (prev) => ({ ...prev, abnehmen: undefined, mangel: undefined }), replace: true });
  const decided = (sentence: string) => {
    closeDialogs();
    setDone(sentence);
    announce(sentence);
    focusOn("job-result");
  };
  const why = useQuery(whyQuery(id));
  const pkg = useQuery({ ...packageQuery(job.package_id ?? ""), enabled: Boolean(job.package_id) });
  const { site } = job.document;
  const running = job.visit_open ? job.visits.find((visit) => visit.state === "open") : undefined;

  const facts: [label: string, value: string | null | undefined, mono?: boolean][] = [
    [t("jobs.type"), job.job_type_name],
    [t("jobs.address"), site ? placeOf({ ...site, location_label: null }, t) : job.location_label ?? job.document.site_ref ?? placeOf(job, t)],
    [t("jobs.customer"), job.customer_name],
    [t("jobs.serial"), job.serial, true],
    [t("jobs.install"), job.document.install],
    [t("jobs.registers"), job.document.registers?.map((register) => `${register.code} (${register.unit})`).join(", ")],
    [t("jobs.assets"), job.document.assets?.join(", "), true],
    [t("jobs.notBefore"), job.not_before ? formatDate(job.not_before) : null],
    [t(job.agreed?.basis === "notice" ? "jobs.announced" : job.agreed?.basis === "client" ? "jobs.byClient" : "jobs.agreed"), job.agreed ? formatAgreed(job.agreed) : null],
    [t("jobs.alternative"), job.agreed?.alternative ? formatAgreed(job.agreed.alternative) : null],
    [t("jobs.appointment"), job.policy.policy === "none" ? t("jobs.noAppointment") : null],
    [t("jobs.due"), formatDate(job.due)],
    [t("jobs.created"), formatDateTime(job.created_at)],
    [t("jobs.catalog"), job.catalog_version],
  ];

  return (
    <Page
      title={t("jobs.job", { reference: job.reference })}
      actions={
        job.notice || job.visits.some((visit) => visit.state === "failed") ? (
          <Link to="/desk/auftraege/$id/akte" params={{ id: job.id }} className="btn">
            {t("money.record")}
          </Link>
        ) : null
      }
    >
      {done ? (
        <p className="notice mb-4" id="job-result" tabIndex={-1}>
          <Yes />
          <span>{done}</span>
        </p>
      ) : null}
      <Flags job={job} />
      <div className="row mb-5" id="job-state" tabIndex={-1}>
        <Status kind={JOB_SHAPE[job.state]}>{t(`status.job.${job.state}`)}</Status>
        {running ? <Status kind="wait">{t("visit.running", { time: `${formatDate(running.started_at)} ${formatTime(running.started_at)}` })}</Status> : null}
        <Link to="/desk/auftraege" className="faint">
          {t("jobs.all")}
        </Link>
      </div>
      <div className="two">
        <div className="stack gap-5">
          <section className="card pad" aria-labelledby="job-facts">
            <h2 id="job-facts" className="mt-0 mb-4">
              {t("jobs.facts")}
            </h2>
            <dl className="facts">
              {facts.map(([label, value, mono]) =>
                value ? (
                  <div key={label}>
                    <dt>{label}</dt>
                    <dd className={mono ? "font-mono text-ink" : undefined}>{value}</dd>
                  </div>
                ) : null,
              )}
            </dl>
          </section>
          <Acceptance job={job} />
          <Visits job={job} />
          <ResultPanel job={job} />
          <Results job={job} />
          <Money job={job} />
          <section className="card pad" aria-labelledby="job-history">
            <h2 id="job-history" className="mt-0 mb-3">
              {t("jobs.history")}
            </h2>
            <Timeline
              entries={job.history.map((entry) => ({
                id: String(entry.seq),
                at: entry.at,
                label: entry.label,
                note: entry.reason ? t("jobs.historyReason", { reason: entry.reason }) : undefined,
                by: byLine(t, entry.by),
              }))}
            />
          </section>
        </div>
        <div className="stack gap-5 aside">
          <Answer
            title={t("eligibility.job")}
            eligibility={why.data?.eligibility}
            fallback={why.isPending ? t("app.loading") : why.error ? t("jobs.whyUnknown") : t("eligibility.noFirm")}
          />
          {job.policy.policy === "client" ? <ClientAppointment job={job} /> : null}
          {job.policy.policy === "none" ? null : <HouseholdLink job={job} />}
          <section className="card pad" aria-labelledby="job-where">
            <h2 id="job-where" className="mt-0 mb-2">
              {t("jobs.where")}
            </h2>
            {why.data ? <p className="soft mt-0 mb-2">{why.data.assignment.sentence}</p> : null}
            {job.package_id ? (
              <p className="m-0">
                {`${t("jobs.inPackage")} `}
                <Link to="/desk/pakete/$id" params={{ id: job.package_id }}>
                  {pkg.data ? `${pkg.data.firm_name} · ${packageLine(t, pkg.data)}` : (job.firm_name ?? job.package_id)}
                </Link>
              </p>
            ) : (
              <p className="m-0">{t("jobs.noPackage")}</p>
            )}
          </section>
          <WorkOrder job={job} />
        </div>
      </div>
      <AcceptDialog job={search.abnehmen ? job : null} onClose={closeDialogs} onDone={decided} />
      <ObjectSheet job={search.mangel ? job : null} onClose={closeDialogs} onDone={decided} />
    </Page>
  );
}
