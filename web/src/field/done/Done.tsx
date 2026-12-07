import { Link } from "../../lite/Link";
import { useWaitingOfJob } from "../kept";
import { KeptActions, KeptVisit, NeedsYou, useDiscard } from "./Kept";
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
      <p className="e-goes">{sent ? t("field.job.sent") : t("field.done.goes", { recipient: summary.recipient })}</p>
      <ul className="e-lines num">
        {summary.lines.map((line) => (
          <li key={`${line.label}-${line.value}`}>{line.value ? `${line.label}: ${line.value}` : line.label}</li>
        ))}
      </ul>
      {summary.held ? (
        <p className="e-held">
          <Status kind="mark">{t("field.done.held")}</Status>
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
  const wait = useWaitingOfJob(id);
  const discarding = useDiscard(wait);
  if (wait) {
    const where = job.data ? addressLine(job.data) : wait.label;
    return (
      <Frame
        back={dayPath()}
        where={where}
        heading={t(wait.state === "needs" ? "field.waiting.needs" : wait.state === "sending" ? "field.waiting.sending" : "field.waiting.stored")}
        actions={
          <>
            {wait.state === "needs" ? null : <KeptActions wait={wait} onDiscard={discarding.ask} />}
            <Link to={wait.state === "needs" ? jobPath(id) : dayPath()} className="btn primary large">
              {t(wait.state === "needs" ? "field.capture.toJob" : "field.toDay")}
            </Link>
          </>
        }
      >
        {wait.state === "needs" ? <NeedsYou wait={wait} onDiscard={discarding.ask} /> : <KeptVisit wait={wait} />}
        {discarding.sheet}
      </Frame>
    );
  }
  if (!job.data && !ended) {
    return job.error ? (
      <Frame back={dayPath()} where={t("field.name")} heading={t("field.name")}>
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
          {t("field.toDay")}
        </Link>
      </div>
      <Link to={jobPath(next)} className="btn primary large">
        {t("field.done.next")}
      </Link>
    </>
  ) : (
    <Link to={dayPath()} className="btn primary large">
      {t("field.toDay")}
    </Link>
  );
  // Without the service's answer in this tab (another phone, a cleared tab) the job's own state is all there is to say.
  const heading = ended?.summary.title ?? job.data?.state_label ?? t("field.name");
  return (
    <Frame back={dayPath()} where={job.data ? addressLine(job.data) : t("field.name")} heading={heading} actions={actions}>
      {ended ? <Summary summary={ended.summary} /> : <p className="soft">{t(job.data?.state === "failed" ? "field.job.over" : "field.job.done")}</p>}
    </Frame>
  );
}
