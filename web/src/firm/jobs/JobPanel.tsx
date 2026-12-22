import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { FirmJob } from "../../api/contract";
import { useT } from "../../i18n";
import { formatAgreed, formatDate, formatDateTime, formatWish } from "../../i18n/format";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { MoneyLines } from "../../ui/MoneyLines";
import { Sheet } from "../../ui/Sheet";
import { Status } from "../../ui/Status";
import { problemText } from "../../ui/states";
import { firmJobQuery } from "../queries";
import { houseOf, JobState } from "./state";
import { VisitBlock } from "./VisitBlock";

type Props = { id: string | undefined; known: FirmJob | undefined; onClose: () => void; onAssign: (id: string) => void };
const labels = (defects: readonly { label: string }[]) => defects.map((defect) => defect.label).join(", ");

/** One job of the firm: its facts and every visit with what was recorded. */
export function JobPanel({ id, known, onClose, onAssign }: Props) {
  const t = useT();
  const detail = useQuery({ ...firmJobQuery(id ?? ""), enabled: Boolean(id) });
  const read = detail.data?.id === id ? detail.data : undefined;
  const job = read ?? known;
  const title = job ? job.location_label ?? `${job.street} ${houseOf(job)}` : t("app.loading");
  // Newest first: what happened last is what the office asks about.
  const visits = read ? [...read.visits].reverse() : [];
  const rework = read?.rework ?? known?.rework ?? null;

  return (
    <Sheet title={title} isOpen={Boolean(id)} onOpenChange={(open) => !open && onClose()}>
      {job ? (
        <>
          <p className="soft">{[[job.postcode, job.town].filter(Boolean).join(" "), job.job_type_name].filter(Boolean).join(" · ")}</p>
          {rework ? (
            <div className="notice info rework">
              <Icon name="info" className="icon" />
              <div className="stack gap-2">
                <p className="m-0 strong">{t("firmMoney.reworkBand", { returns: rework.returns, labels: labels(rework.defects) })}</p>
                {rework.note ? <blockquote className="quote">{rework.note}</blockquote> : null}
                <Button onPress={() => onAssign(job.id)}>{t("firmMoney.assign")}</Button>
              </div>
            </div>
          ) : null}
          <dl className="facts">
            <div><dt>{t("firm.job.reference")}</dt><dd>{job.reference}</dd></div>
            {job.customer_name ? <div>
              <dt>{t("firm.job.customer")}</dt>
              <dd>{job.customer_name}</dd>
            </div> : null}
            {job.serial ? (
              <div>
                <dt>{t("firm.job.serial")}</dt>
                <dd className="font-mono">{job.serial}</dd>
              </div>
            ) : null}
            {job.install ? (
              <div>
                <dt>{t("firm.job.install")}</dt>
                <dd>{job.install}</dd>
              </div>
            ) : null}
            <div>
              <dt>{t("firm.job.due")}</dt>
              <dd>{formatDate(job.due)}</dd>
            </div>
            {job.not_before ? (
              <div>
                <dt>{t("firm.job.notBefore")}</dt>
                <dd>{formatDate(job.not_before)}</dd>
              </div>
            ) : null}
            {job.agreed ? (
              <div>
                <dt>{t(job.agreed.basis === "notice" ? "firm.job.announced" : job.agreed.basis === "client" ? "firm.job.byClient" : "firm.job.agreed")}</dt>
                <dd>{formatAgreed(job.agreed)}</dd>
              </div>
            ) : null}
            {job.agreed?.alternative && job.alternative_places ? (
              <div>
                <dt>{t("firm.job.alternative")}</dt>
                <dd>
                  {formatAgreed(job.agreed.alternative)}
                  <span className="soft block">{t("firm.job.places", { taken: job.alternative_places.taken, places: job.alternative_places.places })}</span>
                </dd>
              </div>
            ) : null}
            {job.day_request ? (
              <div>
                <dt>{t("firm.job.wish")}</dt>
                <dd>
                  <strong>{formatWish(job.day_request)}</strong>
                  <span className="soft block">{t("firm.job.wishHint", { date: formatDate(job.day_request.created_at) })}</span>
                </dd>
              </div>
            ) : null}
            <div>
              <dt>{t("firm.job.state")}</dt>
              <dd>
                <JobState job={job} />
              </dd>
            </div>
            {job.visit ? (
              <div>
                <dt>{t("firm.job.underWay")}</dt>
                <dd>
                  {t("firm.job.underWayText", { started: formatDateTime(job.visit.started_at), contact: formatDateTime(job.visit.last_contact) })}
                  <span className="soft block">{t("firm.job.underWayHint")}</span>
                </dd>
              </div>
            ) : null}
          </dl>
          {read && (read.notice || read.objections.length > 0) ? (
            <section className="stack gap-2" aria-labelledby="firm-job-acceptance">
              <h3 id="firm-job-acceptance" className="m-0">
                {t("firmMoney.acceptance")}
              </h3>
              {read.notice ? <p className="soft m-0">{read.notice.sentence}</p> : null}
              {read.acceptance ? (
                <p className="m-0">
                  <Status kind="done">{t("firmMoney.accepted", { date: formatDate(read.acceptance.accepted_on), how: read.acceptance.how.label })}</Status>
                </p>
              ) : null}
              {read.objections.length > 0 ? (
                <ul className="returns">
                  {read.objections.map((objection) => (
                    <li key={objection.id}>
                      <Status kind="critical">
                        <span className="wrap">{t("firmMoney.returned", { date: formatDate(objection.created_at), labels: labels(objection.defects) })}</span>
                      </Status>
                      {objection.note ? <blockquote className="quote">{objection.note}</blockquote> : null}
                    </li>
                  ))}
                </ul>
              ) : null}
            </section>
          ) : null}
          {read && read.money.lines.length > 0 ? (
            <section className="stack gap-2" aria-labelledby="firm-job-money">
              <h3 id="firm-job-money" className="m-0">
                {t("firmMoney.money")}
              </h3>
              <MoneyLines
                lines={read.money.lines}
                empty=""
                statementLink={(statement) => (
                  <Link to="/f/abrechnung/$id" params={{ id: statement }}>
                    {t("firmMoney.toStatement")}
                  </Link>
                )}
              />
            </section>
          ) : null}
          {read && (read.notice || read.visits.some((visit) => visit.state === "failed")) ? (
            <p className="m-0">
              <Link to="/f/akte/$id" params={{ id: job.id }}>
                {t("firmMoney.record")}
              </Link>
            </p>
          ) : null}
          <section aria-labelledby="firm-job-visits">
            <h3 id="firm-job-visits" className="mt-0 mb-2">
              {t("firm.job.visits")}
            </h3>
            {detail.error ? (
              <p className="field-error" role="alert">
                {problemText(t, detail.error)}
              </p>
            ) : detail.isPending ? (
              <p className="soft">{t("app.loading")}</p>
            ) : visits.length === 0 ? (
              <p className="soft">{t("firm.job.noVisits")}</p>
            ) : (
              <ul className="firm-visits">
                {visits.map((visit) => (
                  <VisitBlock key={visit.id} job={job.id} visit={visit} />
                ))}
              </ul>
            )}
          </section>
        </>
      ) : detail.error ? (
        <p className="field-error" role="alert">
          {problemText(t, detail.error)}
        </p>
      ) : null}
      <div className="sheet-actions">
        <Button large onPress={onClose}>
          {t("app.close")}
        </Button>
      </div>
    </Sheet>
  );
}
