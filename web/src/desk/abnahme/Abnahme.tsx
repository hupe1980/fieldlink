import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useMemo, useState } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { api, call, idempotencyKey } from "../../api/client";
import type { AcceptanceItem } from "../../api/contract";
import { acceptancesQuery, waitingCountQuery } from "../../api/money";
import { ApiProblem } from "../../api/problem";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { placeOf } from "../jobs/address";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Page } from "../../ui/Page";
import { Sheet } from "../../ui/Sheet";
import { EmptyState, ErrorState, problemText, Skeleton } from "../../ui/states";
import { Status } from "../../ui/Status";
import { AcceptDialog } from "../jobs/AcceptDialog";

const route = getRouteApi("/desk/abnahme");
type Result = { sentence: string; refused: string[] };

/** Every job that waits for acceptance, the marked ones first: accept several at once, or one, or report a defect. */
/** The selected jobs by firm, in the order they appear. */
const byFirm = (jobs: readonly AcceptanceItem[]) => {
  const groups = new Map<string, AcceptanceItem[]>();
  for (const job of jobs) groups.set(job.firm_name, [...(groups.get(job.firm_name) ?? []), job]);
  return [...groups];
};

export function Abnahme() {
  const t = useT();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/desk/abnahme" });
  const queryClient = useQueryClient();
  const onlyMarked = search.vorgemerkt === 1;
  const list = useInfiniteQuery(acceptancesQuery(onlyMarked));
  const counts = useQuery(waitingCountQuery);
  const [confirming, setConfirming] = useState(false);
  const [result, setResult] = useState<Result>();

  const items = useMemo(() => list.data?.pages.flatMap((page) => page.items) ?? [], [list.data]);
  const picked = useMemo(() => new Set(search.auswahl?.split(",") ?? []), [search.auswahl]);
  const selected = items.filter((item) => picked.has(item.job_id));
  const allPicked = items.length > 0 && items.every((item) => picked.has(item.job_id));
  const marked = counts.data?.marked ?? 0;
  const single = items.find((item) => item.job_id === search.abnehmen);

  const pick = (ids: readonly string[], on: boolean) => {
    const next = new Set(picked);
    for (const id of ids) if (on) next.add(id);
    else next.delete(id);
    void navigate({ search: (prev) => ({ ...prev, auswahl: next.size > 0 ? [...next].join(",") : undefined }), replace: true });
  };
  const say = (next: Result) => {
    setResult(next);
    announce([next.sentence, ...next.refused].filter(Boolean).join(" "));
    focusOn("abnahme-result");
  };
  const refresh = () => queryClient.invalidateQueries({ predicate: (query) => ["acceptances", "inbox", "jobs", "statements"].includes(String(query.queryKey[0])) });

  const accept = useMutation({
    mutationFn: (jobs: AcceptanceItem[]) =>
      call(api.POST("/api/v1/acceptances", { headers: idempotencyKey(), body: { jobs: jobs.map((job) => job.job_id), reserved: [] } })),
    onSuccess: async (answer) => {
      setConfirming(false);
      await navigate({ search: (prev) => ({ ...prev, auswahl: undefined }), replace: true });
      say({ sentence: t("abnahme.done", { count: answer.accepted }), refused: [] });
      await refresh();
    },
    onError: async (error, jobs) => {
      setConfirming(false);
      // All or nothing: each refused job is named, the others stay selected for a second try.
      const refused =
        error instanceof ApiProblem
          ? error.faults.flatMap((fault) => {
              const index = /^\/jobs\/(\d+)$/.exec(fault.field)?.[1];
              const job = index === undefined ? undefined : jobs[Number(index)];
              return job ? [t("abnahme.refused", { reference: job.reference, sentence: fault.sentence })] : [];
            })
          : [];
      say({ sentence: refused.length > 0 ? "" : problemText(t, error), refused });
      await refresh();
    },
  });

  // The sentence counts every waiting job, whichever chip is chosen.
  const lead = counts.data ? t("abnahme.lead", { count: counts.data.total, marked }) : undefined;

  return (
    <Page title={t("abnahme.title")} lead={lead}>
      <div className="chips scroll mb-4">
        <ToggleButtonGroup
          aria-label={t("abnahme.filters")}
          className="chips"
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={[onlyMarked ? "marked" : "all"]}
          onSelectionChange={(keys) => void navigate({ search: (prev) => ({ ...prev, vorgemerkt: keys.has("marked") ? (1 as const) : undefined, auswahl: undefined }), replace: true })}
        >
          <ToggleButton id="all" className="chip">
            {t("abnahme.all")}
          </ToggleButton>
          <ToggleButton id="marked" className="chip">
            {t("abnahme.marked")}
            {marked > 0 ? <span className="chip-count num">{marked}</span> : null}
          </ToggleButton>
        </ToggleButtonGroup>
      </div>

      {result ? (
        <div className={`notice ${result.refused.length > 0 ? "no" : ""} mb-4`} id="abnahme-result" tabIndex={-1}>
          {result.refused.length > 0 ? <Icon name="warn" className="icon" /> : <Icon name="check" className="icon" />}
          <div>
            {result.sentence ? <p className="m-0">{result.sentence}</p> : null}
            {result.refused.length > 0 ? (
              <ul className="plain">
                {result.refused.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            ) : null}
          </div>
        </div>
      ) : null}

      {selected.length > 0 ? (
        <div className="selection-bar" role="group" aria-label={t("abnahme.selection")}>
          <p className="m-0 num" role="status">
            {t("abnahme.selected", { count: selected.length })}
          </p>
          <Button variant="primary" onPress={() => setConfirming(true)}>
            {t("abnahme.accept")}
          </Button>
        </div>
      ) : null}

      {list.error ? (
        <ErrorState error={list.error} onRetry={() => void list.refetch()} />
      ) : !list.data ? (
        <Skeleton rows={6} />
      ) : items.length === 0 ? (
        <EmptyState calm title={onlyMarked ? t("abnahme.emptyMarked") : t("abnahme.empty")}>
          {onlyMarked ? (
            <Link to="/desk/abnahme" className="btn">
              {t("abnahme.showAll")}
            </Link>
          ) : null}
        </EmptyState>
      ) : (
        <>
          <div className="card table-wrap">
            <table className="table mtable abnahme-table" aria-label={t("abnahme.table")}>
              <thead>
                <tr>
                  <th scope="col" className="c-check">
                    <label className="pick">
                      <input type="checkbox" checked={allPicked} onChange={(event) => pick(items.map((item) => item.job_id), event.target.checked)} />
                      <span className="pick-text">{t("abnahme.selectAll")}</span>
                    </label>
                  </th>
                  <th scope="col">{t("abnahme.columns.reference")}</th>
                  <th scope="col">{t("abnahme.columns.address")}</th>
                  <th scope="col">{t("abnahme.columns.firm")}</th>
                  <th scope="col">{t("abnahme.columns.submitted")}</th>
                  <th scope="col">{t("abnahme.columns.acceptBy")}</th>
                  <th scope="col">{t("abnahme.columns.marks")}</th>
                  <th scope="col" className="c-num">
                    {t("abnahme.columns.returns")}
                  </th>
                  <th scope="col">
                    <span className="sr-only">{t("abnahme.columns.actions")}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {items.map((item) => (
                  <tr key={item.job_id} {...(picked.has(item.job_id) ? { "data-picked": "" } : {})} {...(item.marks.length > 0 ? { "data-marked": "" } : {})}>
                    <td className="c-check">
                      <label className="pick">
                        <input type="checkbox" checked={picked.has(item.job_id)} onChange={(event) => pick([item.job_id], event.target.checked)} />
                        <span className="sr-only">{t("abnahme.select", { reference: item.reference })}</span>
                      </label>
                    </td>
                    <td className="c-ref">
                      <Link to="/desk/auftraege/$id" params={{ id: item.job_id }} className="ref">
                        {item.reference}
                      </Link>
                    </td>
                    <td className="c-address">{placeOf(item, t)}</td>
                    <td className="c-firm">{item.firm_name}</td>
                    <td className="c-date num" data-label={t("abnahme.columns.submitted")}>
                      {formatDate(item.submitted_at)}
                    </td>
                    <td className="c-date num" data-label={t("abnahme.columns.acceptBy")}>
                      {formatDate(item.accept_by)}
                      {item.working_days_left > 1 ? <span className="cell-note">{t("abnahme.daysLeft", { count: item.working_days_left })}</span> : <Status kind="soon">{t("abnahme.today")}</Status>}
                    </td>
                    <td className="c-marks">
                      {item.marks.map((mark) => (
                        <Status key={mark.kind} kind="info">
                          {t(`abnahme.mark.${mark.kind}`)}
                        </Status>
                      ))}
                    </td>
                    <td className="c-num num" data-label={t("abnahme.columns.returns")}>
                      {item.returns > 0 ? item.returns : null}
                    </td>
                    <td className="c-actions">
                      <Link to="/desk/auftraege/$id" params={{ id: item.job_id }} className="btn quiet" aria-label={t("abnahme.viewNamed", { reference: item.reference })}>
                        {t("abnahme.view")}
                      </Link>
                      <Link to="/desk/abnahme" search={(prev) => ({ ...prev, abnehmen: item.job_id })} className="btn" aria-label={t("abnahme.acceptNamed", { reference: item.reference })}>
                        {t("abnahme.accept")}
                      </Link>
                      <Link to="/desk/auftraege/$id" params={{ id: item.job_id }} search={{ mangel: 1 }} className="btn quiet" aria-label={t("abnahme.objectNamed", { reference: item.reference })}>
                        {t("abnahme.object")}
                      </Link>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="row justify-between mt-3">
            <p className="faint m-0 num" role="status">
              {list.hasNextPage ? t("abnahme.shownMore", { count: items.length }) : t("abnahme.shown", { count: items.length })}
            </p>
            {list.hasNextPage ? (
              <Button isPending={list.isFetchingNextPage} onPress={() => void list.fetchNextPage()}>
                {t("abnahme.more")}
              </Button>
            ) : null}
          </div>
        </>
      )}

      <Sheet title={t("abnahme.confirmTitle", { count: selected.length })} role="alertdialog" isOpen={confirming} onOpenChange={setConfirming}>
        <p>{t("abnahme.confirmText", { count: selected.length })}</p>
        <p className="label">{t("abnahme.goesOut")}</p>
        <ul className="goes-out">
          {byFirm(selected).map(([firm, jobs]) => (
            <li key={firm}>
              <strong>{t("abnahme.firmJobs", { firm, count: jobs.length })}</strong>
              <span className="soft num">{jobs.map((job) => job.reference).join(", ")}</span>
            </li>
          ))}
        </ul>
        <div className="sheet-actions">
          <Button variant="primary" large isPending={accept.isPending} onPress={() => accept.mutate(selected)}>
            {t("abnahme.accept")}
          </Button>
          <Button variant="quiet" large onPress={() => setConfirming(false)}>
            {t("app.back")}
          </Button>
        </div>
      </Sheet>
      <AcceptDialog
        job={single ? { id: single.job_id, reference: single.reference } : null}
        onClose={() => void navigate({ search: (prev) => ({ ...prev, abnehmen: undefined }), replace: true })}
        onDone={(sentence) => {
          void navigate({ search: (prev) => ({ ...prev, abnehmen: undefined, auswahl: undefined }), replace: true });
          say({ sentence, refused: [] });
        }}
      />
    </Page>
  );
}
