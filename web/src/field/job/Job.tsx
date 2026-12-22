import { useState } from "react";
import { ApiProblem } from "../../api/problem";
import { formatDate } from "../../i18n/format";
import { Band } from "../../lite/Band";
import { Button } from "../../lite/Button";
import { Link } from "../../lite/Link";
import { navigate } from "../../lite/location";
import { Sheet } from "../../lite/Sheet";
import { announce } from "../../ui/announce";
import { Status } from "../../ui/Status";
import { useCompleteness } from "../completeness";
import { dropDraft, useDraft } from "../draft";
import { useWaitingFor } from "../kept";
import { finishVisit, WaitRefused } from "../outbox";
import { hasValue, places, submissionOf } from "../evidence";
import { Frame, Waiting } from "../Frame";
import { useT, type T } from "../i18n";
import { isOffline, useAction } from "../net";
import { capturePath, dayPath, donePath, jobPath, outcomePath } from "../paths";
import { Problem } from "../Problem";
import { abandonVisit, lastEnded, startVisit, useHome, useJob, type Home, type JobDetail } from "../queries";
import { addressLine } from "../words";
import { Summary } from "../done/Done";
import { KeptActions, KeptVisit, NeedsYou, useDiscard } from "../done/Kept";

/** Why a visit could not begin, in the contract's words. */
function startRefusal(t: T, error: unknown): string[] | null {
  if (!(error instanceof ApiProblem)) return null;
  if (error.code === "not-eligible") {
    const sentences = error.faults.length > 0 ? error.faults.map((fault) => fault.sentence) : [error.detail ?? ""];
    return [...sentences.map((sentence) => t("field.job.notEligible", { sentence })), ...(error.from ? [t("field.job.from", { date: formatDate(error.from) })] : [])];
  }
  // The service says which it is: the job was cancelled, or its first day has not come.
  if (error.code === "wrong-state") return [error.detail ?? t("field.job.cancelled")];
  if (error.code === "invalid-input" && error.faults.some((fault) => fault.code === "before-not-before")) return [error.detail ?? ""];
  if (error.code === "conflict") return [t("field.job.taken")];
  return null;
}

/** A job's overview: its facts, its steps with what is recorded, and the one next action. */
export function Job({ id }: { id: string }) {
  const t = useT();
  const home = useHome();
  const job = useJob(id);
  if (job.error instanceof ApiProblem && job.error.status === 404) {
    return (
      <Frame back={dayPath()} where={t("field.name")} heading={t("field.notFound")}>
        <Link to={dayPath()} className="btn large mt-5">
          {t("field.toDay")}
        </Link>
      </Frame>
    );
  }
  if (!job.data || !home.data) {
    return job.error || home.error ? (
      <Frame back={dayPath()} where={t("field.name")} heading={t("field.name")}>
        <Problem error={job.error ?? home.error} />
      </Frame>
    ) : (
      <Waiting back={dayPath()} />
    );
  }
  return <JobOf job={job.data} home={home.data} />;
}

function JobOf({ job, home }: { job: JobDetail; home: Home }) {
  const t = useT();
  const visit = job.visit?.id ?? null;
  const draft = useDraft(visit);
  const decided = useCompleteness(job, draft, home);
  const start = useAction();
  const finish = useAction();
  const abandon = useAction();
  const [confirm, setConfirm] = useState(false);
  const [noSignal, setNoSignal] = useState(false);
  const wait = useWaitingFor(visit);
  const discarding = useDiscard(wait);
  const all = places(job);
  const unmet = decided?.state === "decided" ? decided.answer.items : [];
  const complete = decided?.state === "decided" && decided.answer.complete;
  const next = all.find((place) => !hasValue(job, draft, place.capture)) ?? all.find((place) => unmet.some((item) => item.capture === place.capture.id));
  const ended = job.state === "done" || job.state === "failed" ? lastEnded(job.id) : null;
  const refusal = startRefusal(t, start.error);
  const pathOf = (capture: string) => {
    const place = all.find((candidate) => candidate.capture.id === capture);
    return place ? capturePath(job.id, place.step.id, place.capture.id) : jobPath(job.id);
  };

  const begin = () =>
    start.run(async () => {
      setNoSignal(false);
      try {
        await startVisit(job.id);
      } catch (error) {
        // „Darf er?" is the service's to decide at the door: a start waits for a connection.
        if (isOffline(error)) return setNoSignal(true);
        throw error;
      }
    });
  const send = () =>
    finish.run(async () => {
      if (!visit) return;
      try {
        await finishVisit({ visit, job: job.id, label: `${job.job_type_name} · ${addressLine(job)}`, kind: "submit", body: submissionOf(job, draft) }, job.visit?.started_at ?? "");
      } catch (error) {
        // The refusal is the waiting visit's: it is shown from there.
        if (error instanceof WaitRefused) return;
        throw error;
      }
      navigate(donePath(job.id), { replace: true, within: jobPath(job.id) });
    });
  const discard = () =>
    abandon.run(async () => {
      if (!visit) return;
      await abandonVisit(visit);
      dropDraft(visit);
      setConfirm(false);
      announce(t("field.job.abandon"));
    });

  if (wait && wait.state !== "needs") {
    return (
      <Frame
        back={dayPath(job.day)}
        where={addressLine(job)}
        heading={job.job_type_name}
        actions={
          <>
            <KeptActions wait={wait} onDiscard={discarding.ask} />
            <Link to={dayPath(job.day)} className="btn primary large">
              {t("field.toDay")}
            </Link>
          </>
        }
      >
        <KeptVisit wait={wait} />
        {discarding.sheet}
      </Frame>
    );
  }

  const notYet = job.state === "open" && job.not_before && job.not_before.slice(0, 10) > home.today ? job.not_before : null;
  const actions = notYet ? (
    <p className="e-note">{t("field.job.notYet", { date: formatDate(notYet) })}</p>
  ) : job.state === "open" ? (
      <>
        <p className="e-note">{t(job.serial ? "field.job.startHint" : "field.job.siteStartHint")}</p>
        <Button variant="primary" large pending={start.pending} onClick={() => void begin()}>
          {t("field.job.start")}
        </Button>
      </>
    ) : job.state === "started" ? (
      <>
        <div className="e-second">
          <Link to={outcomePath(job.id)} className="btn quiet">
            {t("field.job.cannot")}
          </Link>
          <Button variant="quiet" onClick={() => setConfirm(true)}>
            {t("field.job.abandon")}
          </Button>
        </div>
        {complete ? (
          <Button variant="primary" large pending={finish.pending} onClick={() => void send()}>
            {t("field.job.finish")}
          </Button>
        ) : next ? (
          <Link to={capturePath(job.id, next.step.id, next.capture.id)} className="btn primary large">
            {t("field.job.next")}
          </Link>
        ) : decided?.state === "failed" ? (
          <Button variant="primary" large onClick={decided.retry}>
            {t("field.connection.retry")}
          </Button>
        ) : (
          <Button variant="primary" large pending>
            {t("field.job.checking")}
          </Button>
        )}
      </>
    ) : (
      <Link to={dayPath()} className="btn primary large">
        {t("field.toDay")}
      </Link>
    );

  return (
    <Frame back={dayPath(job.state === "open" || job.state === "started" ? job.day : null)} where={addressLine(job)} heading={job.job_type_name} actions={actions}>
      <ul className="e-facts">
        <li>{addressLine(job)}</li>
        <li>{t("field.day.reference", { reference: job.reference })}</li>
        {job.customer_name ? <li>{job.customer_name}</li> : null}
        {job.serial ? <li className="num">{t("field.job.meter", { serial: job.serial })}</li> : null}
        {job.install ? <li>{t("field.job.install", { install: job.install })}</li> : null}
        {job.registers.length ? <li className="num">{t("field.job.registers", { registers: job.registers.map((register) => `${register.code} ${register.unit}`).join(" · ") })}</li> : null}
        <li className="num">{t("field.job.due", { date: formatDate(job.due) })}</li>
        {job.failed_visits > 0 ? <li className="num">{t("field.job.failedVisits", { failed: job.failed_visits, allowed: job.attempts_allowed })}</li> : null}
      </ul>

      {job.rework ? (
        <Band kind="info">
          <p>{t("field.job.rework", { labels: job.rework.defects.map((defect) => defect.label).join(", ") })}</p>
          {job.rework.note ? <p className="e-quote">{job.rework.note}</p> : null}
        </Band>
      ) : null}
      {wait?.state === "needs" ? <NeedsYou wait={wait} onDiscard={discarding.ask} /> : null}
      {noSignal ? (
        <Band kind="critical" urgent action={<Button onClick={() => void begin()}>{t("field.connection.retry")}</Button>}>
          {t("field.job.startOffline")}
        </Band>
      ) : null}
      {refusal ? (
        <Band kind="critical" urgent>
          {refusal.map((sentence) => (
            <p key={sentence}>{sentence}</p>
          ))}
        </Band>
      ) : (
        <Problem error={start.error} />
      )}
      <Problem error={finish.error} />
      <Problem error={abandon.error} />

      {job.state === "done" || job.state === "failed" ? (
        <>
          <p className="e-ended">
            <Status kind={job.state === "done" ? "done" : "critical"}>{job.state_label}</Status>
          </p>
          {ended ? <Summary summary={ended.summary} sent /> : <p className="soft">{t(job.state === "done" ? "field.job.done" : "field.job.over")}</p>}
        </>
      ) : (
        <section aria-labelledby="job-steps">
          <h2 id="job-steps" className="sr-only">
            {t("field.job.steps")}
          </h2>
          <ol className="e-steps">
            {job.steps.map((step) => (
              <li key={step.id}>
                <h3>{step.label}</h3>
                <ul>
                  {step.captures.map((capture) => {
                    const filled = hasValue(job, draft, capture) || draft.captures[capture.id] !== undefined;
                    const missing = unmet.some((item) => item.capture === capture.id);
                    const state = !filled ? "open" : missing ? "missing" : "done";
                    const row = (
                      <>
                        <span className="e-capture">{capture.label}</span>
                        <Status kind={state === "done" ? "done" : state === "missing" ? "info" : "neutral"}>{t(`field.job.state.${state}`)}</Status>
                      </>
                    );
                    return (
                      <li key={capture.id}>
                        {job.state === "started" ? (
                          <Link to={capturePath(job.id, step.id, capture.id)} className="e-row">
                            {row}
                          </Link>
                        ) : (
                          <span className="e-row">{row}</span>
                        )}
                      </li>
                    );
                  })}
                </ul>
              </li>
            ))}
          </ol>
        </section>
      )}

      {job.state === "started" && decided?.state === "decided" && !complete && unmet.length > 0 ? (
        <section className="e-missing" aria-labelledby="job-missing">
          <h2 id="job-missing">{t("field.job.missing")}</h2>
          <ul>
            {unmet.map((item) => (
              <li key={`${item.capture}-${item.register ?? ""}-${item.code}`}>
                <Link to={pathOf(item.capture)}>{item.sentence}</Link>
              </li>
            ))}
          </ul>
        </section>
      ) : null}

      {discarding.sheet}
      <Sheet title={t("field.abandon.title")} role="alertdialog" open={confirm} onClose={() => setConfirm(false)}>
        <p>{t("field.abandon.text")}</p>
        <div className="sheet-actions">
          <Button large pending={abandon.pending} onClick={() => void discard()}>
            {t("field.abandon.confirm")}
          </Button>
          <Button variant="quiet" large onClick={() => setConfirm(false)}>
            {t("field.back")}
          </Button>
        </div>
      </Sheet>
    </Frame>
  );
}
