import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, call, type Schemas } from "../../api/client";
import { useT } from "../../i18n";
import { formatDate, formatDateTime, formatWish } from "../../i18n/format";
import { announce } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Copy } from "../../ui/Copy";
import { problemText } from "../../ui/states";

const OPEN = new Set<Schemas["Job"]["state"]>(["created", "offered", "placed", "unplaced"]);

/** The household's appointment page: the open wish, and a link to hand on through the Auftraggeber's own letter or message. */
export function HouseholdLink({ job }: { job: Schemas["Job"] }) {
  const t = useT();
  const queryClient = useQueryClient();
  const make = useMutation({
    mutationFn: () => call(api.POST("/api/v1/jobs/{id}/household-link", { params: { path: { id: job.id } }, body: {} })),
    onSuccess: async () => {
      announce(t("household.made"));
      await queryClient.invalidateQueries({ queryKey: ["jobs", "one", job.id] });
    },
  });
  const linkable = OPEN.has(job.state) && !job.erased_at;
  // A client-owned job's wish is the Auftraggeber's to answer: its own card shows it.
  const wish = job.policy.policy === "client" ? null : job.day_request;
  if (!linkable && !wish) return null;
  const made = make.data;

  return (
    <section className="card pad stack gap-3" aria-labelledby="job-household">
      <h2 id="job-household" className="m-0">
        {t("household.title")}
      </h2>
      {wish ? (
        <div className="notice m-0">
          <span>
            <strong>{t("household.wish", { days: formatWish(wish) })}</strong>
            <span className="soft block">{t("household.wishAt", { date: formatDate(wish.created_at) })}</span>
          </span>
        </div>
      ) : null}
      {linkable ? (
        <>
          <p className="soft m-0">{t("household.lead")}</p>
          {made ? (
            <div className="stack gap-2">
              <code className="break-all">{made.url}</code>
              <Copy text={made.url} label={t("household.copy")} />
              <p className="soft m-0">{t("household.once")}</p>
            </div>
          ) : job.household_link_at ? (
            <p className="m-0">{t("household.exists", { at: formatDateTime(job.household_link_at) })}</p>
          ) : null}
          {make.error ? (
            <p className="field-error m-0" role="alert">
              {problemText(t, make.error)}
            </p>
          ) : null}
          <Button isPending={make.isPending} onPress={() => make.mutate()}>
            {t(job.household_link_at ? "household.makeAgain" : "household.make")}
          </Button>
        </>
      ) : null}
    </section>
  );
}
