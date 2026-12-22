import { useId, type ReactNode } from "react";
import type { Schemas } from "../api/client";
import { useT } from "../i18n";
import { formatDate } from "../i18n/format";
import { Icon } from "../ui/Icon";

type Props = {
  title: string;
  eligibility: Schemas["Eligibility"] | null | undefined;
  /** Said instead of an answer when there is none to give. */
  fallback?: ReactNode;
};

/** The answer to „Darf er?": yes or no, each reason as its sentence, and the earliest day where waiting cures it. */
export function Answer({ title, eligibility, fallback }: Props) {
  const t = useT();
  const id = useId();
  return (
    <section className="card answer" aria-labelledby={id}>
      <h2 id={id}>{title}</h2>
      {eligibility ? (
        <>
          <p className={`verdict ${eligibility.eligible ? "yes" : "no"}`}>
            {eligibility.eligible ? <Icon name="check" className="icon" /> : <Icon name="warn" className="icon" />}
            {t(eligibility.eligible ? "eligibility.yes" : "eligibility.no")}
          </p>
          {eligibility.reasons.length > 0 ? (
            <ul>
              {eligibility.reasons.map((reason) => (
                <li key={`${reason.subject}-${reason.nachweis}-${reason.code}`}>{reason.sentence}</li>
              ))}
            </ul>
          ) : null}
          {eligibility.from ? <p className="from">{t("eligibility.from", { date: formatDate(eligibility.from) })}</p> : null}
          <p className="on faint">{t("eligibility.on", { date: formatDate(eligibility.on) })}</p>
        </>
      ) : (
        <p className="on soft">{fallback}</p>
      )}
    </section>
  );
}
