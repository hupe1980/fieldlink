import { Link } from "../../lite/Link";
import { Status } from "../../ui/Status";
import { Frame, Waiting } from "../Frame";
import { useT } from "../i18n";
import { dayPath, jobPath } from "../paths";
import { Problem } from "../Problem";
import { lastEnded, useJob, type Ended } from "../queries";
import { addressLine } from "../words";

/** What left for the client, in the service's words. */
export function Summary({ summary, sent = false }: { summary: Ended["summary"]; sent?: boolean }) {
  const t = useT();
  return (
    <>
      <p className="e-goes">{sent ? t("einsatz.job.sent") : t("einsatz.done.goes", { recipient: summary.recipient })}</p>
      <ul className="e-lines num">
        {summary.lines.map((line) => (
          <li key={`${line.label}-${line.value}`}>{line.value ? `${line.label}: ${line.value}` : line.label}</li>
        ))}
      </ul>
      {summary.held ? (
        <p className="e-held">
          <Status kind="mark">{t("einsatz.done.held")}</Status>
        </p>
      ) : null}
    </>
  );
}

/** The end of a visit: what leaves, and the way to the next meter of the building. */
export function Done({ id }: { id: string }) {
  const t = useT();
  const job = useJob(id);
  const ended = lastEnded(id);
  if (!job.data && !ended) {
    return job.error ? (
      <Frame back={dayPath()} where={t("einsatz.name")} heading={t("einsatz.name")}>
        <Problem error={job.error} />
      </Frame>
    ) : (
      <Waiting back={dayPath()} />
    );
  }
  const next = ended?.summary.next_job_id ?? null;
  const actions = next ? (
    <>
      <div className="e-second">
        <Link to={dayPath()} className="btn quiet">
          {t("einsatz.toDay")}
        </Link>
      </div>
      <Link to={jobPath(next)} className="btn primary large">
        {t("einsatz.done.next")}
      </Link>
    </>
  ) : (
    <Link to={dayPath()} className="btn primary large">
      {t("einsatz.toDay")}
    </Link>
  );
  // Without the service's answer in this tab (another phone, a cleared tab) the job's own state is all there is to say.
  const heading = ended?.summary.title ?? job.data?.state_label ?? t("einsatz.name");
  return (
    <Frame back={dayPath()} where={job.data ? addressLine(job.data) : t("einsatz.name")} heading={heading} actions={actions}>
      {ended ? <Summary summary={ended.summary} /> : <p className="soft">{t(job.data?.state === "failed" ? "einsatz.job.over" : "einsatz.job.done")}</p>}
    </Frame>
  );
}
