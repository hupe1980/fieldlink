import { Link } from "@tanstack/react-router";
import type { Job } from "../../api/contract";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Status } from "../../ui/Status";

const labels = (defects: readonly { label: string }[]) => defects.map((defect) => defect.label).join(", ");

/** Where acceptance stands: the notice's sentence, the state, each return with its note, and the two decisions while it waits. */
export function Acceptance({ job }: { job: Job }) {
  const t = useT();
  if (!job.notice && job.objections.length === 0) return null;
  const waiting = job.state === "submitted" && job.notice;
  return (
    <section className="card pad stack gap-3" aria-labelledby="job-acceptance">
      <h2 id="job-acceptance" className="m-0">
        {t("acceptance.title")}
      </h2>
      {job.notice ? <p className="soft m-0">{job.notice.sentence}</p> : null}
      {waiting && job.notice ? (
        <p className="m-0">
          <Status kind="info">
            {job.working_days_left === null
              ? t("acceptance.waiting", { date: formatDate(job.notice.accept_by) })
              : job.working_days_left <= 1
                ? t("acceptance.waitingToday", { date: formatDate(job.notice.accept_by) })
                : t("acceptance.waitingDays", { date: formatDate(job.notice.accept_by), count: job.working_days_left })}
          </Status>
        </p>
      ) : null}
      {job.acceptance ? (
        <div>
          <p className="m-0">
            <Status kind="done">{t("acceptance.accepted", { date: formatDate(job.acceptance.accepted_on), how: job.acceptance.how.label })}</Status>
          </p>
          {job.acceptance.reserved.length > 0 ? <p className="mt-1 mb-0">{t("acceptance.reserved", { labels: labels(job.acceptance.reserved) })}</p> : null}
        </div>
      ) : null}
      {job.objections.length > 0 ? (
        <ul className="returns">
          {job.objections.map((objection) => (
            <li key={objection.id}>
              <Status kind="critical">
                <span className="wrap">{t("acceptance.returned", { date: formatDate(objection.created_at), labels: labels(objection.defects) })}</span>
              </Status>
              {objection.note ? <blockquote className="quote">{objection.note}</blockquote> : null}
            </li>
          ))}
        </ul>
      ) : null}
      {waiting ? (
        <div className="row">
          <Link to="/desk/auftraege/$id" params={{ id: job.id }} search={{ abnehmen: 1 }} className="btn primary">
            {t("acceptance.accept")}
          </Link>
          <Link to="/desk/auftraege/$id" params={{ id: job.id }} search={{ mangel: 1 }} className="btn">
            {t("acceptance.object")}
          </Link>
        </div>
      ) : null}
    </section>
  );
}
