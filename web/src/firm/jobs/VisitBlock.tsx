import { useQueryClient } from "@tanstack/react-query";
import type { Schemas } from "../../api/lite";
import { useT } from "../../i18n";
import { formatDate, formatDateTime, sameMinute } from "../../i18n/format";
import { Photo } from "../../ui/Photo";
import { Status } from "../../ui/Status";
import { firmPhotoQuery } from "../queries";

type Visit = Schemas["VisitView"];

const time = (instant: string) => formatDateTime(instant).slice(-5);


/** What one visit recorded, as the firm reads it. Every value is text. */
export function VisitBlock({ job, visit }: { job: string; visit: Visit }) {
  const t = useT();
  const failed = t("firm.job.photoFailed");
  const queryClient = useQueryClient();
  const photo = (digest: string) => () => queryClient.fetchQuery(firmPhotoQuery(job, digest));
  return (
    <li className="firm-visit">
      <h4>{t("firm.job.visit", { n: visit.attempt, date: `${formatDate(visit.started_at)}, ${time(visit.started_at)}${visit.finished_at ?? visit.ended_at ? `–${time(visit.finished_at ?? visit.ended_at ?? "")}` : ""}` })}</h4>
      {visit.person ? <p className="soft">{t("firm.job.by", { name: visit.person.name })}</p> : null}
      {visit.state === "open" ? <p>{t("firm.job.running", { time: time(visit.started_at) })}</p> : null}
      {visit.state === "submitted" ? <p>{t("firm.job.submitted")}</p> : null}
      {visit.finished_at && visit.ended_at && !sameMinute(visit.finished_at, visit.ended_at) ? (
        <p className="soft">{t("firm.job.late", { finished: formatDateTime(visit.finished_at), received: formatDateTime(visit.ended_at) })}</p>
      ) : null}
      {visit.outcome ? (
        <p>
          {visit.reason ? t("firm.job.outcome", { outcome: visit.outcome.label, reason: visit.reason.label }) : t("firm.job.outcomePlain", { outcome: visit.outcome.label })}
          {visit.responsible ? ` ${t("firm.job.responsible", { party: visit.responsible.label })}` : null}
        </p>
      ) : null}
      {visit.dispute?.state === "open" ? (
        <p>
          <Status kind="mark">{t("firm.job.disputed")}</Status>
        </p>
      ) : visit.dispute?.resolved_at ? (
        <p className="soft">{t("firm.job.resolved", { date: formatDate(visit.dispute.resolved_at) })}</p>
      ) : null}
      {visit.note ? <p>{t("firm.job.note", { note: visit.note })}</p> : null}
      {visit.outcome_photo ? (
        <div className="firm-photos">
          <Photo id={visit.outcome_photo.digest} load={photo(visit.outcome_photo.digest)} alt={t("firm.job.outcomePhoto")} failed={failed} width={visit.outcome_photo.width} height={visit.outcome_photo.height} />
        </div>
      ) : null}
      {visit.captures.length > 0 ? (
        <dl className="firm-captures">
          {visit.captures.map((capture) => (
            <div key={capture.capture}>
              <dt>{`${capture.step_label} · ${capture.label}`}</dt>
              <dd>
                {capture.scan ? <span className="font-mono">{`${capture.scan.serial} `}</span> : null}
                {capture.scan ? <span className="soft">{t(capture.scan.entered === "scanned" ? "firm.job.scanned" : "firm.job.typed")}</span> : null}
                {capture.readings?.map((reading) => (
                  <span key={reading.register} className="block num">
                    {t("firm.job.reading", { register: reading.register, value: reading.value.replace(".", ","), unit: reading.unit })}
                  </span>
                ))}
                {capture.text ?? null}
                {capture.kind === "opaque" ? t("firm.job.deviceRecord") : null}
                {capture.choice ? capture.choice.label : null}
                {capture.photo ? (
                  <span className="firm-photos">
                    <Photo id={capture.photo.digest} load={photo(capture.photo.digest)} alt={t("firm.job.photo", { label: capture.label })} failed={failed} width={capture.photo.width} height={capture.photo.height} />
                    <span className="soft num block">
                      {t("firm.job.sharpness", { measure: capture.photo.sharpness, threshold: capture.photo.threshold })}
                      {capture.photo.kept ? ` · ${t("firm.job.kept", { reason: capture.photo.kept.note ? `${capture.photo.kept.reason.label}: ${capture.photo.kept.note}` : capture.photo.kept.reason.label })}` : null}
                    </span>
                  </span>
                ) : null}
              </dd>
            </div>
          ))}
        </dl>
      ) : null}
    </li>
  );
}
