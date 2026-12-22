import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import type { FirmJob } from "../../api/contract";
import { call } from "../../api/lite";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { STREET_STATES } from "../../routes/f/strasse.$postcode.$street";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, ErrorState, problemLine, Skeleton } from "../../ui/states";
import { firmApi, streetJobsQuery } from "../queries";
import { AssignSheet } from "./AssignSheet";
import { JobPanel } from "./JobPanel";
import { houseOf, JobState, moneyCell } from "./state";

const route = getRouteApi("/f/strasse/$postcode/$street");

/** A job the office can still give to someone: placed, and nobody stands in front of the meter. */
const plannable = (job: FirmJob) => job.state === "open" || job.state === "assigned";
/** A job the office can select: one it can plan, or a started one, whose assignment it can only take away. */
const selectable = (job: FirmJob) => plannable(job) || job.state === "started";
/** The chip „zugeteilt" shows a started job too: it is still somebody's. */
const under = (job: FirmJob, chip: (typeof STREET_STATES)[number]) => job.state === chip || (chip === "assigned" && job.state === "started");

/** One street: its jobs, a selection, and the two things the office does with it. */
export function Street() {
  const t = useT();
  const { postcode, street } = route.useParams();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/f/strasse/$postcode/$street" });
  const queryClient = useQueryClient();
  const jobs = useQuery(streetJobsQuery(postcode, street));
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [result, setResult] = useState<string>();
  const [confirming, setConfirming] = useState(false);

  const all = jobs.data ?? [];
  const shown = search.state ? all.filter((job) => under(job, search.state as (typeof STREET_STATES)[number])) : all;
  const selected = all.filter((job) => picked.has(job.id) && selectable(job));
  const shownSelectable = shown.filter(selectable);
  const allPicked = shownSelectable.length > 0 && shownSelectable.every((job) => picked.has(job.id));
  const targets = search.zuteilen === "strasse" ? all.filter(plannable) : selected.filter(plannable);

  const say = (sentence: string) => {
    setResult(sentence);
    setPicked(new Set());
    announce(sentence);
    focusOn("firm-result");
  };
  const toggle = (ids: readonly string[], on: boolean) =>
    setPicked((before) => {
      const next = new Set(before);
      for (const id of ids) if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  const close = (key: "zuteilen" | "auftrag") => void navigate({ search: (prev) => ({ ...prev, [key]: undefined }), replace: true });

  const unassign = useMutation({
    mutationFn: (ids: string[]) => call(firmApi.POST("/api/v1/firm/assignments/remove", { body: { jobs: ids } })),
    onSuccess: async (removed) => {
      await queryClient.invalidateQueries({ queryKey: ["firm"] });
      setConfirming(false);
      const ended = removed.abandoned > 0 ? ` ${t("firm.street.abandoned", { count: removed.abandoned })}` : "";
      say(`${t("firm.street.unassigned", { count: removed.removed })}${ended}`);
    },
  });
  const assigned = selected.filter((job) => job.assignment || job.state === "started");
  const started = assigned.filter((job) => job.state === "started");
  const removeAssigned = () => unassign.mutate(assigned.map((job) => job.id));

  return (
    <Page title={t("firm.street.title", { street, postcode })}>
      <p className="-mt-3 mb-4">
        <Link to="/f" className="faint">
          {t("firm.street.all")}
        </Link>
      </p>
      {result ? (
        <p className="notice mb-4" id="firm-result" tabIndex={-1}>
          <Icon name="check" className="icon" />
          <span>{result}</span>
        </p>
      ) : null}

      {jobs.error ? (
        <ErrorState error={jobs.error} onRetry={() => void jobs.refetch()} />
      ) : !jobs.data ? (
        <Skeleton rows={6} />
      ) : all.length === 0 ? (
        <EmptyState title={t("firm.street.gone")}>
          <Link to="/f" className="btn">
            {t("firm.street.all")}
          </Link>
        </EmptyState>
      ) : (
        <>
          <div className="chips scroll mb-4">
            <ToggleButtonGroup
              aria-label={t("firm.street.filters")}
              className="chips"
              selectionMode="single"
              selectedKeys={search.state ? [search.state] : []}
              onSelectionChange={(keys) => {
                const state = STREET_STATES.find((candidate) => keys.has(candidate));
                void navigate({ search: (prev) => ({ ...prev, state }), replace: true });
              }}
            >
              {STREET_STATES.map((state) => (
                <ToggleButton key={state} id={state} className="chip">
                  {t(`firm.state.${state}`)}
                </ToggleButton>
              ))}
            </ToggleButtonGroup>
          </div>

          {selected.length > 0 ? (
            <div className="firm-selection" role="group" aria-label={t("firm.street.selection")}>
              <p className="m-0 num" role="status">
                {t("firm.street.selected", { count: selected.length })}
              </p>
              <div className="row">
                <Button variant="primary" isDisabled={!selected.some(plannable)} onPress={() => void navigate({ search: (prev) => ({ ...prev, zuteilen: "1" as const }) })}>
                  {t("firm.street.assign")}
                </Button>
                <Button isDisabled={assigned.length === 0} isPending={unassign.isPending && !confirming} onPress={() => (started.length > 0 ? setConfirming(true) : removeAssigned())}>
                  {t("firm.street.unassign")}
                </Button>
              </div>
              {unassign.error && !confirming ? (
                <p className="field-error m-0 basis-full" role="alert">
                  {problemLine(t, unassign.error)}
                </p>
              ) : null}
            </div>
          ) : null}

          {shown.length === 0 ? (
            <EmptyState title={t("firm.street.none")}>
              <Link to="/f/strasse/$postcode/$street" params={{ postcode, street }} className="btn">
                {t("firm.street.reset")}
              </Link>
            </EmptyState>
          ) : (
            <div className="card">
              <table className="table firm-table firm-jobs" role="table" aria-label={t("firm.street.table", { street })}>
                <thead role="rowgroup">
                  <tr role="row">
                    <th role="columnheader" scope="col" className="c-check">
                      <label className="firm-check">
                        <input
                          type="checkbox"
                          checked={allPicked}
                          disabled={shownSelectable.length === 0}
                          onChange={(event) =>
                            toggle(
                              shownSelectable.map((job) => job.id),
                              event.target.checked,
                            )
                          }
                        />
                        <span className="firm-check-text">{t("firm.street.selectAll")}</span>
                      </label>
                    </th>
                    {(["house", "customer", "serial", "due", "state", "visits"] as const).map((column) => (
                      <th key={column} role="columnheader" scope="col">
                        {t(`firm.street.columns.${column}`)}
                      </th>
                    ))}
                    <th role="columnheader" scope="col">
                      {t("firmMoney.column")}
                    </th>
                  </tr>
                </thead>
                <tbody role="rowgroup">
                  {shown.map((job) => {
                    const house = houseOf(job);
                    return (
                      <tr key={job.id} role="row" {...(picked.has(job.id) && selectable(job) ? { "data-picked": "" } : {})}>
                        <td role="cell" className="c-check">
                          <label className="firm-check">
                            <input type="checkbox" checked={picked.has(job.id) && selectable(job)} disabled={!selectable(job)} onChange={(event) => toggle([job.id], event.target.checked)} />
                            <span className="sr-only">{t("firm.street.select", { house, customer: job.customer_name ?? job.reference })}</span>
                          </label>
                        </td>
                        <td role="cell" className="c-house num">
                          <Link
                            to="/f/strasse/$postcode/$street"
                            params={{ postcode, street }}
                            search={{ ...search, auftrag: job.id }}
                            className="firm-rowlink"
                            aria-label={t("firm.street.open", { house, customer: job.customer_name ?? job.reference })}
                          >
                            {job.customer_name ? house : [house, job.reference].filter(Boolean).join(" · ")}
                          </Link>
                        </td>
                        <td role="cell" className="c-customer">
                          {job.customer_name}
                        </td>
                        <td role="cell" className="c-serial mono">
                          {job.serial}
                        </td>
                        <td role="cell" className="c-due num" data-label={t("firm.street.columns.due")}>
                          {formatDate(job.due)}
                        </td>
                        <td role="cell" className="c-state">
                          <JobState job={job} />
                        </td>
                        <td role="cell" className="c-visits num">
                          {job.failed_visits > 0 ? t("firm.street.failedVisits", { failed: job.failed_visits, allowed: job.attempts_allowed }) : null}
                        </td>
                        <td role="cell" className="c-money num" data-label={t("firmMoney.column")}>
                          {moneyCell(t, job)}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}

      <AssignSheet
        isOpen={Boolean(search.zuteilen) && Boolean(jobs.data)}
        targets={targets}
        street={search.zuteilen === "strasse" ? { postcode, street } : null}
        onClose={() => close("zuteilen")}
        onDone={(sentence) => {
          close("zuteilen");
          say(sentence);
        }}
      />
      <Sheet
        title={t("firm.street.unassignTitle")}
        role="alertdialog"
        isOpen={confirming}
        onOpenChange={(open) => {
          if (!open) setConfirming(false);
        }}
      >
        <p>{t("firm.street.unassignStarted", { count: started.length })}</p>
        <ul className="goes-out">
          {started.map((job) => (
            <li key={job.id}>{[houseOf(job), job.customer_name ?? job.reference].filter(Boolean).join(" · ")}</li>
          ))}
        </ul>
        {unassign.error ? (
          <p className="field-error" role="alert">
            {problemLine(t, unassign.error)}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button variant="primary" large isPending={unassign.isPending} onPress={removeAssigned}>
            {t("firm.street.unassignConfirm")}
          </Button>
          <Button variant="quiet" large onPress={() => setConfirming(false)}>
            {t("app.back")}
          </Button>
        </div>
      </Sheet>
      <JobPanel
        id={search.auftrag}
        known={all.find((job) => job.id === search.auftrag)}
        onClose={() => close("auftrag")}
        onAssign={(id) => {
          setPicked(new Set([id]));
          void navigate({ search: (prev) => ({ ...prev, auftrag: undefined, zuteilen: "1" as const }), replace: true });
        }}
      />
    </Page>
  );
}
