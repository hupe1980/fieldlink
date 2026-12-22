import type { FirmJob } from "../../api/contract";
import { useT } from "../../i18n";
import { formatAgreed, formatDate, formatWeekday } from "../../i18n/format";
import type { StatusKind } from "../../ui/Status";
import { Status } from "../../ui/Status";


export const JOB_KIND: Record<FirmJob["state"], StatusKind> = { open: "neutral", assigned: "info", started: "info", done: "done", failed: "critical" };

/** Where a job stands for the firm: a shape and a word, and for an assigned job who has it and when. Rework and the money's state come first. */
export function JobState({ job }: { job: FirmJob }) {
  const t = useT();
  if (job.rework) return <Status kind="info">{t("firmMoney.state.rework")}</Status>;
  if (job.line && (job.line.state === "owed" || job.line.state === "sealed" || job.line.state === "paid")) {
    return <Status kind="done">{t(job.line.state === "owed" ? "firmMoney.state.accepted" : "firmMoney.state.settled")}</Status>;
  }
  const state = job.state === "assigned" && job.assignment ? t("firm.street.assignedTo", { name: job.assignment.name, day: formatWeekday(job.assignment.day) }) : t(`firm.state.${job.state}`);
  // Until the visit, the agreed day is what the office plans around.
  const planning = job.state === "open" || job.state === "assigned";
  const agreed = job.agreed && planning ? t("firm.street.agreed", { when: formatAgreed(job.agreed) }) : null;
  // The household asked for other days: the office calls before it plans.
  const wish = job.day_request && planning ? t("firm.street.wish") : null;
  const words = [state, agreed, wish].filter(Boolean).join(" · ");
  return <Status kind={wish ? "info" : JOB_KIND[job.state]}>{words}</Status>;
}

/** „38,50 € · Abnahme bis 03.12.2026" and so on: what the job earns and where that stands; nothing before submission. */
export function moneyCell(t: ReturnType<typeof useT>, job: FirmJob): string | null {
  const line = job.line;
  if (!line) return null;
  const amount = line.amount.text;
  if (line.state === "expected") return t("firmMoney.line.expected", { amount, date: formatDate(line.accept_by ?? line.seal_on) });
  if (line.state === "owed") return t("firmMoney.line.owed", { amount });
  if (line.state === "sealed") return t("firmMoney.line.sealed", { amount, week: line.week.label });
  if (line.state === "paid") return t("firmMoney.line.paid", { amount });
  return line.sentence;
}

/** `12 a` */
export const houseOf = (job: Pick<FirmJob, "house_number" | "addition">) => [job.house_number, job.addition].filter(Boolean).join(" ");
