import { ApiProblem } from "../../api/problem";
import type { Schemas } from "../../api/lite";
import { Button } from "../../lite/Button";
import { Field } from "../../lite/Field";
import { Link } from "../../lite/Link";
import { navigate } from "../../lite/location";
import { Radios } from "../../lite/Radio";
import { Photo as Picture } from "../../ui/Photo";
import { Redirect } from "../capture/Capture";
import { dropDraft, setOutcome, useDraft } from "../draft";
import { Frame, Waiting } from "../Frame";
import { useT } from "../i18n";
import { useAction } from "../net";
import { dayPath, donePath, jobPath, outcomePhotoPath } from "../paths";
import { Problem } from "../Problem";
import { endVisit, photoBytes, useHome, useJob, type Home, type JobDetail } from "../queries";
import { addressLine } from "../words";

type Code = Schemas["OutcomeCode"];

/** The job and the home a screen of an open visit needs, or what to show instead. */
export function useVisit(id: string) {
  const home = useHome();
  const job = useJob(id);
  return { home: home.data, job: job.data, error: job.error ?? home.error };
}

/**
 * „Geht nicht": the honest way out. An outcome of a closed list, its reason, a
 * photo where it asks for one, a note. Who is responsible follows from the
 * choice and is stated, never chosen.
 */
export function Outcome({ id }: { id: string }) {
  const t = useT();
  const { home, job, error } = useVisit(id);
  if (!job || !home) {
    return error ? (
      <Frame back={error instanceof ApiProblem && error.status === 404 ? dayPath() : jobPath(id)} where={t("einsatz.name")} heading={t("einsatz.outcome.title")}>
        <Problem error={error} />
      </Frame>
    ) : (
      <Waiting back={jobPath(id)} />
    );
  }
  if (!job.visit) return <Redirect to={jobPath(id)} />;
  return <OutcomeOf job={job} home={home} visit={job.visit.id} />;
}

function OutcomeOf({ job, home, visit }: { job: JobDetail; home: Home; visit: string }) {
  const t = useT();
  const draft = useDraft(visit).outcome;
  const end = useAction();
  const outcomes = home.outcomes.filter((item) => job.allowed_outcomes.includes(item.code));
  const chosen = outcomes.find((candidate) => candidate.code === draft.outcome) ?? null;
  const reason = chosen?.reasons.find((candidate) => candidate.code === draft.reason) ?? null;
  const responsible = reason?.responsible ?? (chosen && chosen.reasons.length === 0 ? chosen.responsible : null);
  const photo = draft.photo ? (job.photos.find((candidate) => candidate.digest === draft.photo && candidate.capture === "outcome") ?? null) : null;
  const note = draft.note.trim();
  const needsNote = reason?.needs_note ?? false;
  const ready = chosen !== null && (chosen.reasons.length === 0 || reason !== null) && (chosen.photo === "optional" || photo !== null) && (!needsNote || note !== "");
  const attempt = job.failed_visits + 1;
  const fails = chosen !== null && (chosen.ends_job || attempt >= job.attempts_allowed);

  const send = () =>
    end.run(async () => {
      if (!chosen) return;
      await endVisit(job.id, visit, { outcome: chosen.code, reason: reason?.code ?? null, note: note || null, photo: photo?.digest ?? null });
      dropDraft(visit);
      navigate(donePath(job.id), { replace: true });
    });

  return (
    <Frame
      back={jobPath(job.id)}
      where={addressLine(job)}
      heading={t("einsatz.outcome.title")}
      actions={
        <>
          {responsible ? (
            <p className="e-note" role="status">
              {`${t("einsatz.outcome.responsible", { party: responsible.label })} ${fails ? t("einsatz.outcome.fails") : t("einsatz.outcome.stays", { n: attempt, allowed: job.attempts_allowed })}`}
            </p>
          ) : null}
          <Button variant="primary" large disabled={!ready} pending={end.pending} onClick={() => void send()}>
            {t("einsatz.outcome.end")}
          </Button>
        </>
      }
    >
      <Problem error={end.error} />
      <Radios
        legend={t("einsatz.outcome.title")}
        legendHidden
        options={outcomes.map((outcome) => ({ value: outcome.code as string, label: outcome.label }))}
        value={draft.outcome}
        onChange={(code) => setOutcome(visit, { outcome: code as Code, reason: null })}
      />
      {chosen && chosen.reasons.length > 0 ? (
        <div className="e-part">
          <Radios
            legend={t("einsatz.outcome.reason")}
            options={chosen.reasons.map((candidate) => ({ value: candidate.code, label: candidate.label }))}
            value={draft.reason}
            onChange={(code) => setOutcome(visit, { reason: code })}
          />
        </div>
      ) : null}
      {chosen ? (
        <>
          <section className="e-part" aria-labelledby="outcome-photo">
            <h2 id="outcome-photo">
              {t("einsatz.outcome.photo")}
              <small>{t(chosen.photo === "required" ? "einsatz.outcome.required" : "einsatz.outcome.optional")}</small>
            </h2>
            <p className="soft">{t(`einsatz.outcome.hints.${chosen.code}`)}</p>
            {photo ? (
              <Picture
                id={photo.digest}
                load={() => photoBytes(visit, photo.digest, true)}
                alt={t("einsatz.capture.photo.taken")}
                failed={t("einsatz.capture.photo.loadFailed")}
                width={photo.width}
                height={photo.height}
                className="e-shot small"
              />
            ) : null}
            <Link to={outcomePhotoPath(job.id)} className="btn large">
              {t(photo ? "einsatz.outcome.retake" : "einsatz.outcome.take")}
            </Link>
          </section>
          <div className="e-part">
            <Field
              multiline
              label={t(needsNote ? "einsatz.outcome.note" : "einsatz.outcome.noteOptional")}
              value={draft.note}
              maxLength={500}
              required={needsNote}
              onChange={(text) => setOutcome(visit, { note: text })}
            />
          </div>
        </>
      ) : null}
    </Frame>
  );
}
