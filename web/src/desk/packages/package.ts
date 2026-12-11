// How a Paket is said in one line, and how it is called off.
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, call, idempotencyKey, type Schemas } from "../../api/client";
import type { JobState } from "../../api/contract";
import type { T } from "../../i18n";
import { formatDate, formatPostcodes, lastDay } from "../../i18n/format";
import type { Shape } from "../../ui/icons";

type Package = Schemas["Package"];

/** „36 Zählerwechsel · 48143–48149 · fällig bis 31.01.2027" */
export const packageLine = (t: T, pkg: Pick<Package, "count" | "job_type_name" | "postcodes" | "last_due" | "plan">): string =>
  [`${pkg.count} ${pkg.job_type_name}`, formatPostcodes(pkg.postcodes), t("packages.due", { date: formatDate(pkg.last_due) }), pkg.plan ? t("packages.plan", { plan: pkg.plan }) : null].filter(Boolean).join(" · ");

export const PACKAGE_SHAPE: Record<Package["state"], Shape> = { proposed: "open", offered: "wait", taken: "yes", unplaced: "mark" };
export const JOB_SHAPE: Record<JobState, Shape> = { created: "open", offered: "wait", placed: "yes", unplaced: "mark", cancelled: "no", submitted: "yes", accepted: "yes", settled: "yes", failed: "no" };

/** Where a Paket stands, as the sentence under its name. */
export function packageStanding(t: T, pkg: Package, offeredAt?: string): string | null {
  if (pkg.state === "offered" && pkg.answer_due) {
    const due = formatDate(lastDay(pkg.answer_due));
    return offeredAt ? t("packages.calledOff", { date: formatDate(offeredAt), due }) : t("packages.answerDue", { due });
  }
  if (pkg.state === "taken" && pkg.answered_at) return t("packages.taken", { date: formatDate(pkg.answered_at) });
  if (pkg.state === "unplaced" && pkg.reason) {
    return pkg.answered_at
      ? t("packages.unplaced", { date: formatDate(pkg.answered_at), reason: pkg.reason.label })
      : t("packages.unplacedPlain", { reason: pkg.reason.label });
  }
  return null;
}

/** Call a Paket off; every list that showed it is read again. */
export function useCallOff() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => call(api.POST("/api/v1/packages/{id}/call-off", { params: { path: { id }, header: idempotencyKey() } })),
    onSuccess: (pkg) => {
      queryClient.setQueryData(["packages", pkg.id], pkg);
      return queryClient.invalidateQueries();
    },
  });
}
