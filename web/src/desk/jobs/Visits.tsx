import { useState } from "react";
import type { Schemas } from "../../api/client";
import type { Job } from "../../api/contract";
import { useT } from "../../i18n";
import { formatDate, formatDateTime, formatTime, sameMinute } from "../../i18n/format";
import { Button } from "../../ui/Button";
import { Status } from "../../ui/Status";
import { Answer } from "../Answer";
import { DisputeSheets, type DisputeAction } from "./Dispute";
import { Evidence, EvidencePhoto } from "./Evidence";

type Visit = Schemas["VisitView"];

/** A failed visit's dispute as it stands, with the step that is next when `act` is given. */
function DisputeLine({ visit, act }: { visit: Visit; act: ((action: DisputeAction) => void) | undefined }) {
  const t = useT();
  const { dispute } = visit;
  if (dispute?.state === "open") {
    return (
      <div className="visit-dispute">
        <p className="row gap-3">
          <Status kind="info">{t("visit.disputed")}</Status>
          <span className="soft">{t("visit.disputedSince", { date: formatDate(dispute.opened_at) })}</span>
        </p>
        {dispute.note ? <blockquote className="quote">{dispute.note}</blockquote> : null}
        {act ? (
          <p>
            <Button onPress={() => act({ kind: "resolve", visit })}>{t("visit.resolve")}</Button>
          </p>
        ) : null}
      </div>
    );
  }
  if (dispute?.state === "resolved") {
    return (
      <div className="visit-dispute">
        <p>
          <Status kind="done">{t("visit.resolved", { party: dispute.responsible?.label ?? "", date: formatDate(dispute.resolved_at ?? dispute.opened_at) })}</Status>
        </p>
        {dispute.note ? <blockquote className="quote">{dispute.note}</blockquote> : null}
      </div>
    );
  }
  // A visit on a statement is objected to by its line, not here.
  if (!act || visit.state !== "failed" || visit.on_statement) return null;
  return (
    <p>
      <Button variant="quiet" onPress={() => act({ kind: "dispute", visit })}>
        {t("visit.dispute")}
      </Button>
    </p>
  );
}

function Block({ jobId, visit, allowed, act }: { jobId: string; visit: Visit; allowed: boolean; act: ((action: DisputeAction) => void) | undefined }) {
  const t = useT();
  const head = { n: visit.attempt, date: formatDate(visit.started_at), from: formatTime(visit.started_at), firm: visit.firm_name };
  const id = `visit-${visit.id}`;
  return (
    <li className="visit" aria-labelledby={id}>
      <h3 id={id} className="num">
        {visit.ended_at ? t("visit.head", { ...head, to: formatTime(visit.finished_at ?? visit.ended_at) }) : t("visit.headOpen", head)}
      </h3>
      {visit.finished_at && visit.ended_at && !sameMinute(visit.finished_at, visit.ended_at) ? (
        <p className="soft">{t("visit.late", { finished: formatDateTime(visit.finished_at), received: formatDateTime(visit.ended_at) })}</p>
      ) : null}
      {/* Who did it is attribution of a closed visit; while it runs, that is the firm's business. */}
      {visit.person ? <p className="soft">{t("visit.by", { name: visit.person.name })}</p> : null}
      {visit.state === "submitted" ? (
        <p>
          <Status kind="done">{t("visit.submitted")}</Status>
        </p>
      ) : visit.outcome ? (
        <p>
          <Status kind="critical">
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
      {visit.state === "failed" ? <DisputeLine visit={visit} act={act} /> : null}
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

/** Visits newest first; `allowed` adds each one's „Darf er?", `act` the dispute's actions. */
export function VisitList({ jobId, visits, allowed = true, act }: { jobId: string; visits: readonly Visit[]; allowed?: boolean; act?: (action: DisputeAction) => void }) {
  return (
    <ul className="visits">
      {[...visits].reverse().map((visit) => (
        <Block key={visit.id} jobId={jobId} visit={visit} allowed={allowed} act={act} />
      ))}
    </ul>
  );
}

/** The visits of a job, newest first: when, by which firm, how each ended and what it recorded. */
export function Visits({ job }: { job: Job }) {
  const t = useT();
  const [action, setAction] = useState<DisputeAction>(null);
  if (job.visits.length === 0) return null;
  return (
    <section className="card pad" aria-labelledby="job-visits">
      <h2 id="job-visits" className="mt-0 mb-3">
        {t("visit.title")}
      </h2>
      <VisitList jobId={job.id} visits={job.visits} act={setAction} />
      <DisputeSheets action={action} onClose={() => setAction(null)} />
    </section>
  );
}
