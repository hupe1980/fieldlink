import type { JobRecord, Answer } from "../../api/contract";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Status, type StatusKind } from "../Status";

const KIND: Record<Answer["state"], StatusKind> = { yes: "done", no: "critical", open: "neutral" };

/** The three answers of the Akte, each as its question, its status, and the service's sentence. */
export function Answers({ answers }: { answers: JobRecord["answers"] }) {
  const t = useT();
  const rows = [
    ["allowed", answers.allowed],
    ["done", answers.done],
    ["owed", answers.owed],
  ] as const;
  return (
    <section className="card record-answers" aria-label={t("record.answers")}>
      <dl>
        {rows.map(([key, answer]) => {
          return (
            <div key={key} className="record-answer" data-state={answer.state}>
              <dt>{t(`record.${key}`)}</dt>
              <dd className="record-mark">
                <Status kind={KIND[answer.state]}>{t(`record.state.${answer.state}`)}</Status>
              </dd>
              <dd className="record-sentence">
                {answer.sentence}
                {answer.until ? <span className="cell-note">{t("record.until", { date: formatDate(answer.until) })}</span> : null}
              </dd>
            </div>
          );
        })}
      </dl>
    </section>
  );
}
