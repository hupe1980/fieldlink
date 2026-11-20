import type { Akte, Answer } from "../../api/contract";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { shapes, type Shape } from "../shapes";

const SHAPE: Record<Answer["state"], Shape> = { yes: "yes", no: "no", open: "open" };

/** The three answers of the Akte, each as its question, a mark of shape, word and colour, and the service's sentence. */
export function Answers({ answers }: { answers: Akte["answers"] }) {
  const t = useT();
  const rows = [
    ["allowed", answers.allowed],
    ["done", answers.done],
    ["owed", answers.owed],
  ] as const;
  return (
    <section className="card akte-answers" aria-label={t("akte.answers")}>
      <dl>
        {rows.map(([key, answer]) => {
          const Icon = shapes[SHAPE[answer.state]];
          return (
            <div key={key} className="akte-answer" data-state={answer.state}>
              <dt>{t(`akte.${key}`)}</dt>
              <dd className="akte-mark">
                <Icon />
                {t(`akte.state.${answer.state}`)}
              </dd>
              <dd className="akte-sentence">
                {answer.sentence}
                {answer.until ? <span className="cell-note">{t("akte.until", { date: formatDate(answer.until) })}</span> : null}
              </dd>
            </div>
          );
        })}
      </dl>
    </section>
  );
}
