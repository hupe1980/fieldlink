import { useQuery, useSuspenseQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { jobQuery, paketQuery, whyQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { formatAgreed, formatDate, formatDateTime } from "../../i18n/format";
import { announce, focusOn } from "../../ui/announce";
import { shapes } from "../../ui/icons";
import { Page } from "../../ui/Page";
import { Status } from "../../ui/Status";
import { Timeline } from "../../ui/Timeline";
import { Answer } from "../Answer";
import { formatTime } from "../format";
import { JOB_SHAPE, paketLine } from "../pakete/paket";
import { AcceptDialog } from "./AcceptDialog";
import { Acceptance } from "./Acceptance";
import { Flags } from "./Flags";
import { Money } from "./Money";
import { ObjectSheet } from "./ObjectSheet";
import { ResultPanel } from "./ResultPanel";
import { Results } from "./Results";
import { Visits } from "./Visits";

const route = getRouteApi("/desk/auftraege/$id");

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
  const paket = useQuery({ ...paketQuery(job.paket_id ?? ""), enabled: Boolean(job.paket_id) });
  const { site } = job.document;
  const running = job.visit_open ? job.visits.find((visit) => visit.state === "open") : undefined;

  const facts: [label: string, value: string | null | undefined, mono?: boolean][] = [
    [t("jobs.type"), job.job_type_name],
    [t("jobs.address"), site ? `${site.street} ${site.house_number}${site.addition ? ` ${site.addition}` : ""}, ${site.postcode} ${site.town}` : job.location_label ?? job.document.site_ref],
    [t("jobs.customer"), job.customer_name],
    [t("jobs.serial"), job.serial, true],
    [t("jobs.registers"), job.document.registers?.map((register) => `${register.code} (${register.unit})`).join(", ")],
    [t("jobs.assets"), job.document.assets?.join(", "), true],
    [t("jobs.notBefore"), job.not_before ? formatDate(job.not_before) : null],
    [t("jobs.agreed"), job.agreed ? formatAgreed(job.agreed) : null],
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
            {t("money.akte")}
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
            <Timeline entries={job.history.map((entry) => ({ id: String(entry.seq), at: entry.at, label: entry.label, note: entry.reason ? t("jobs.historyReason", { reason: entry.reason }) : undefined }))} />
          </section>
        </div>
        <div className="stack gap-5 aside">
          <Answer
            title={t("eligibility.job")}
            eligibility={why.data?.eligibility}
            fallback={why.isPending ? t("app.loading") : why.error ? t("jobs.whyUnknown") : t("eligibility.noFirm")}
          />
          <section className="card pad" aria-labelledby="job-where">
            <h2 id="job-where" className="mt-0 mb-2">
              {t("jobs.where")}
            </h2>
            {why.data ? <p className="soft mt-0 mb-2">{why.data.assignment.sentence}</p> : null}
            {job.paket_id ? (
              <p className="m-0">
                {`${t("jobs.inPaket")} `}
                <Link to="/desk/pakete/$id" params={{ id: job.paket_id }}>
                  {paket.data ? `${paket.data.firm_name} · ${paketLine(t, paket.data)}` : (job.firm_name ?? job.paket_id)}
                </Link>
              </p>
            ) : (
              <p className="m-0">{t("jobs.noPaket")}</p>
            )}
          </section>
        </div>
      </div>
      <AcceptDialog job={search.abnehmen ? job : null} onClose={closeDialogs} onDone={decided} />
      <ObjectSheet job={search.mangel ? job : null} onClose={closeDialogs} onDone={decided} />
    </Page>
  );
}
