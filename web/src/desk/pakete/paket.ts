// How a Paket is said in one line, and how it is called off.
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, call, idempotencyKey, type Schemas } from "../../api/client";
import type { JobState } from "../../api/contract";
import type { T } from "../../i18n";
import { formatDate, formatPostcodes, lastDay } from "../../i18n/format";
import type { Shape } from "../../ui/icons";

type Paket = Schemas["Paket"];

/** „36 Zählerwechsel · 48143–48149 · fällig bis 31.01.2027" */
export const paketLine = (t: T, paket: Pick<Paket, "count" | "job_type_name" | "postcodes" | "last_due">): string =>
  [`${paket.count} ${paket.job_type_name}`, formatPostcodes(paket.postcodes), t("pakete.due", { date: formatDate(paket.last_due) })].filter(Boolean).join(" · ");

export const PAKET_SHAPE: Record<Paket["state"], Shape> = { proposed: "open", offered: "wait", taken: "yes", unplaced: "mark" };
export const JOB_SHAPE: Record<JobState, Shape> = { created: "open", offered: "wait", placed: "yes", unplaced: "mark", cancelled: "no", submitted: "yes", accepted: "yes", settled: "yes", failed: "no" };

/** Where a Paket stands, as the sentence under its name. */
export function paketStanding(t: T, paket: Paket, offeredAt?: string): string | null {
  if (paket.state === "offered" && paket.answer_due) {
    const due = formatDate(lastDay(paket.answer_due));
    return offeredAt ? t("pakete.calledOff", { date: formatDate(offeredAt), due }) : t("pakete.answerDue", { due });
  }
  if (paket.state === "taken" && paket.answered_at) return t("pakete.taken", { date: formatDate(paket.answered_at) });
  if (paket.state === "unplaced" && paket.reason) {
    return paket.answered_at
      ? t("pakete.unplaced", { date: formatDate(paket.answered_at), reason: paket.reason.label })
      : t("pakete.unplacedPlain", { reason: paket.reason.label });
  }
  return null;
}

/** Call a Paket off; every list that showed it is read again. */
export function useCallOff() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => call(api.POST("/api/v1/packages/{id}/call-off", { params: { path: { id }, header: idempotencyKey() } })),
    onSuccess: (paket) => {
      queryClient.setQueryData(["pakete", paket.id], paket);
      return queryClient.invalidateQueries();
    },
  });
}
