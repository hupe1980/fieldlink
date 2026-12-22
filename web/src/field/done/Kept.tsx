// A finished visit that is still on the phone, in words: where it stands, when
// it was finished, and the one way to let it go, which names the job.
import { useState } from "react";
import { formatTime } from "../../i18n/format";
import { Band } from "../../lite/Band";
import { Button } from "../../lite/Button";
import { Sheet } from "../../lite/Sheet";
import { announce } from "../../ui/announce";
import { Status } from "../../ui/Status";
import { dropDraft } from "../draft";
import { useT } from "../i18n";
import { discardVisit, type WaitingVisit } from "../kept";
import { flush } from "../outbox";

/** „Auf diesem Gerät gespeichert" or „Wird gesendet", with the time the Monteur finished. */
export function KeptVisit({ wait }: { wait: WaitingVisit }) {
  const t = useT();
  return (
    <>
      <p className="e-ended">
        <Status kind="info">{t(wait.state === "sending" ? "field.waiting.sending" : "field.waiting.stored")}</Status>
      </p>
      <p className="e-lead">{t("field.waiting.text")}</p>
      <p className="soft num">{t("field.waiting.finished", { time: formatTime(wait.finished_at) })}</p>
    </>
  );
}

/** „Braucht dich": what the service would not take, in its own sentences. */
export function NeedsYou({ wait, onDiscard }: { wait: WaitingVisit; onDiscard: () => void }) {
  const t = useT();
  const refusal = wait.refusal;
  const incomplete = refusal?.code === "not-complete";
  return (
    <Band
      kind="critical"
      urgent
      action={
        <Button variant="quiet" onClick={onDiscard}>
          {t("field.waiting.discard")}
        </Button>
      }
    >
      <p>
        <strong>{`${t("field.waiting.needs")}:`}</strong> {t(incomplete ? "field.job.refused" : "field.waiting.refused")}
      </p>
      {refusal?.detail && !incomplete ? <p>{refusal.detail}</p> : null}
      {refusal && refusal.sentences.length > 0 ? (
        <ul className="e-plain">
          {refusal.sentences.map((sentence) => (
            <li key={sentence}>{sentence}</li>
          ))}
        </ul>
      ) : null}
    </Band>
  );
}

/** „Jetzt senden" and „Verwerfen" for a stored visit. */
export function KeptActions({ wait, onDiscard }: { wait: WaitingVisit; onDiscard: () => void }) {
  const t = useT();
  return (
    <div className="e-second">
      <Button variant="quiet" pending={wait.state === "sending"} onClick={() => void flush()}>
        {t("field.waiting.sendNow")}
      </Button>
      <Button variant="quiet" onClick={onDiscard}>
        {t("field.waiting.discard")}
      </Button>
    </div>
  );
}

/** The confirmation that names the job; only „Verwerfen" removes it. */
export function useDiscard(wait: WaitingVisit | null, onDiscarded?: () => void) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const sheet = wait ? (
    <Sheet title={t("field.waiting.discardTitle")} role="alertdialog" open={open} onClose={() => setOpen(false)}>
      <p>{t("field.waiting.discardText", { job: wait.label })}</p>
      <div className="sheet-actions">
        <Button
          large
          onClick={() => {
            discardVisit(wait.visit);
            dropDraft(wait.visit);
            setOpen(false);
            announce(t("field.waiting.discard"));
            onDiscarded?.();
          }}
        >
          {t("field.waiting.discard")}
        </Button>
        <Button variant="quiet" large onClick={() => setOpen(false)}>
          {t("field.back")}
        </Button>
      </div>
    </Sheet>
  ) : null;
  return { ask: () => setOpen(true), sheet };
}
