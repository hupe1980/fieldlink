import { useState, type FormEvent } from "react";
import { call, open as api, type Schemas } from "../api/lite";
import { problemSentence } from "../api/problem";
import { formatDate } from "../i18n/format";
import { Button } from "../lite/Button";
import { Field } from "../lite/Field";
import { Radios } from "../lite/Radio";
import { Sheet } from "../lite/Sheet";
import { useT } from "./i18n";
import type { AnswerSheet } from "./Offer";

type OfferData = Schemas["Offer"];
type Code = Schemas["DeclineCode"];
const REASONS: readonly Code[] = ["no-capacity", "outside-area", "price", "other"];

/** The firm's two answers. A refusal means the offer changed meanwhile: the page then shows what is true now. */
function useAnswer(offerKey: string, onDone: (offer: OfferData) => void, onStale: () => void) {
  const [pending, setPending] = useState<"take" | "decline" | null>(null);
  const [error, setError] = useState<{ of: "take" | "decline"; problem: unknown } | null>(null);
  const send = async (of: "take" | "decline", request: () => Promise<OfferData>) => {
    setPending(of);
    setError(null);
    try {
      onDone(await request());
    } catch (problem) {
      setError({ of, problem });
      onStale();
    } finally {
      setPending(null);
    }
  };
  return {
    pending,
    error,
    take: () => send("take", () => call(api.POST("/api/v1/offers/{key}/take", { params: { path: { key: offerKey } }, body: {} }))),
    decline: (body: Schemas["DeclineRequest"]) => send("decline", () => call(api.POST("/api/v1/offers/{key}/decline", { params: { path: { key: offerKey } }, body }))),
  };
}

type Props = { offerKey: string; offer: OfferData; sheet: AnswerSheet; onClose: () => void; onDone: (offer: OfferData) => void; onStale: () => void };

/** The firm's two answers, each behind its own confirmation. */
export function Answers({ offerKey, offer, sheet, onClose, onDone, onStale }: Props) {
  const t = useT();
  const { package: pkg } = offer;
  const [reason, setReason] = useState<Code | null>(null);
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const answer = useAnswer(offerKey, onDone, onStale);
  const due = formatDate(pkg.last_due);
  const noteMissing = reason === "other" && !note.trim();
  const words = { offline: t("error.offline"), unknown: t("error.unknown") };
  const setSheet = (_: null) => onClose();

  function submitDecline(event: FormEvent) {
    event.preventDefault();
    setTried(true);
    if (!reason || noteMissing) return;
    void answer.decline({ reason, ...(note.trim() ? { note: note.trim() } : {}) });
  }

  return (
    <>
      <Sheet title={t("offer.takeTitle")} role="alertdialog" open={sheet === "take"} onClose={() => setSheet(null)}>
        <p>{t("offer.takeConsequence", { count: pkg.count, type: pkg.job_type_name, due })}</p>
        {answer.error?.of === "take" ? (
          <p className="field-error" role="alert">
            {problemSentence(answer.error.problem, words)}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button variant="primary" large pending={answer.pending === "take"} onClick={() => void answer.take()}>
            {t("offer.confirmTake")}
          </Button>
          <Button variant="quiet" large onClick={() => setSheet(null)}>
            {t("app.back")}
          </Button>
        </div>
      </Sheet>

      <Sheet title={t("offer.declineTitle")} open={sheet === "decline"} onClose={() => setSheet(null)}>
        <form onSubmit={submitDecline} noValidate className="grid gap-4">
          <Radios
            legend={t("offer.why")}
            options={REASONS.map((code) => ({ value: code, label: t(`offer.reasons.${code}`) }))}
            value={reason}
            onChange={setReason}
            error={tried && !reason ? t("offer.reasonMissing") : undefined}
          />
          {reason === "other" ? (
            <Field label={t("offer.note")} multiline value={note} onChange={setNote} required maxLength={500} error={tried && noteMissing ? t("offer.noteMissing") : undefined} />
          ) : null}
          <p className="soft">{t("offer.noHarm")}</p>
          {answer.error?.of === "decline" ? (
            <p className="field-error" role="alert">
              {problemSentence(answer.error.problem, words)}
            </p>
          ) : null}
          <div className="sheet-actions">
            <Button type="submit" large pending={answer.pending === "decline"}>
              {t("offer.confirmDecline")}
            </Button>
            <Button variant="quiet" large onClick={() => setSheet(null)}>
              {t("app.back")}
            </Button>
          </div>
        </form>
      </Sheet>
    </>
  );
}
