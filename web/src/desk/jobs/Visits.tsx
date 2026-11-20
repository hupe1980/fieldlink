import type { Schemas } from "../../api/client";
import type { Job } from "../../api/contract";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Status } from "../../ui/Status";
import { Answer } from "../Answer";
import { formatTime } from "../format";
import { Evidence, EvidencePhoto } from "./Evidence";

type Visit = Schemas["VisitView"];

function Block({ jobId, visit, allowed }: { jobId: string; visit: Visit; allowed: boolean }) {
  const t = useT();
  const head = { n: visit.attempt, date: formatDate(visit.started_at), from: formatTime(visit.started_at), firm: visit.firm_name };
  const id = `visit-${visit.id}`;
  return (
    <li className="visit" aria-labelledby={id}>
      <h3 id={id} className="num">
        {visit.ended_at ? t("visit.head", { ...head, to: formatTime(visit.ended_at) }) : t("visit.headOpen", head)}
      </h3>
      {/* Who did it is attribution of a closed visit; while it runs, that is the firm's business. */}
      {visit.person ? <p className="soft">{t("visit.by", { name: visit.person.name })}</p> : null}
      {visit.state === "submitted" ? (
        <p>
          <Status kind="yes">{t("visit.submitted")}</Status>
        </p>
      ) : visit.outcome ? (
        <p>
          <Status kind="no">
            <span className="wrap">
              {visit.reason
                ? t("visit.ended", { outcome: visit.outcome.label, reason: visit.reason.label, party: visit.responsible?.label ?? "" })
                : t("visit.endedPlain", { outcome: visit.outcome.label, party: visit.responsible?.label ?? "" })}
            </span>
          </Status>
        </p>
      ) : null}
      {visit.note ? (
        <p className="visit-note">
          <span className="label">{`${t("visit.note")} `}</span>
          {visit.note}
        </p>
      ) : null}
      {visit.outcome_photo ? <EvidencePhoto jobId={jobId} photo={visit.outcome_photo} label={t("visit.outcomePhoto")} measured={false} /> : null}
      {visit.captures.length > 0 ? (
        <>
          <h4>{t("visit.evidence")}</h4>
          <Evidence jobId={jobId} visit={visit} />
        </>
      ) : null}
      {allowed && visit.eligibility ? (
        <div className="visit-allowed" role="group" aria-label={t("visit.allowed")}>
          <Answer title={t("eligibility.firm")} eligibility={visit.eligibility.firm} />
          <Answer title={t("eligibility.job")} eligibility={visit.eligibility.person} />
        </div>
      ) : null}
    </li>
  );
}

/** Visits newest first; `allowed` adds each one's „Darf er?". */
export function VisitList({ jobId, visits, allowed = true }: { jobId: string; visits: readonly Visit[]; allowed?: boolean }) {
  return (
    <ul className="visits">
      {[...visits].reverse().map((visit) => (
        <Block key={visit.id} jobId={jobId} visit={visit} allowed={allowed} />
      ))}
    </ul>
  );
}

/** The visits of a job, newest first: when, by which firm, how each ended and what it recorded. */
export function Visits({ job }: { job: Job }) {
  const t = useT();
  if (job.visits.length === 0) return null;
  return (
    <section className="card pad" aria-labelledby="job-visits">
      <h2 id="job-visits" className="mt-0 mb-3">
        {t("visit.title")}
      </h2>
      <VisitList jobId={job.id} visits={job.visits} />
    </section>
  );
}
