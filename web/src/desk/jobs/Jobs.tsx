import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";
import { Input, SearchField, ToggleButton, ToggleButtonGroup } from "react-aria-components";
import type { JobListItem, JobState } from "../../api/contract";
import { jobsQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Button } from "../../ui/Button";
import { SearchIcon } from "../../ui/icons";
import { Page } from "../../ui/Page";
import { EmptyState, ErrorState } from "../../ui/states";
import { Status } from "../../ui/Status";
import { Table, type TableColumn } from "../../ui/Table";
import { JOB_SHAPE } from "../pakete/paket";

const route = getRouteApi("/desk/auftraege/");
type Item = JobListItem;
const STATES: readonly JobState[] = ["created", "offered", "placed", "unplaced", "cancelled", "submitted", "accepted", "settled", "failed"];
const SLASH = "/";
const jobId = (job: Item) => job.id;
const jobHref = (job: Item) => `/desk/auftraege/${job.id}`;

/** The search field writes to the URL a moment after the last key, so typing stays fluent. */
function useSearchText(q: string | undefined, write: (q: string) => void) {
  const [text, setText] = useState(q ?? "");
  const [seen, setSeen] = useState(q);
  if (seen !== q) {
    setSeen(q);
    if ((q ?? "") !== text.trim()) setText(q ?? "");
  }
  useEffect(() => {
    if (text.trim() === (q ?? "")) return;
    const timer = setTimeout(() => write(text.trim()), 250);
    return () => clearTimeout(timer);
  }, [text, q, write]);
  return [text, setText] as const;
}

/** Every job: search, filters as chips, all of it in the URL. */
export function Jobs() {
  const t = useT();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/desk/auftraege/" });
  const jobs = useInfiniteQuery({ ...jobsQuery(search), placeholderData: keepPreviousData });
  const [text, setText] = useSearchText(search.q, (q) => void navigate({ search: (prev) => ({ ...prev, q: q || undefined }), replace: true }));

  const items = useMemo(() => jobs.data?.pages.flatMap((page) => page.items) ?? [], [jobs.data]);
  const filtered = Boolean(search.q || search.state || search.covered === false || search.paket || search.marked);

  const columns = useMemo<TableColumn<Item>[]>(
    () => [
    { id: "reference", header: t("jobs.columns.reference"), cell: (job) => <span className="ref">{job.reference}</span> },
    { id: "address", header: t("jobs.columns.address"), cell: (job) => job.location_label ?? `${job.street} ${job.house_number}, ${job.postcode} ${job.town}` },
    { id: "customer", header: t("jobs.columns.customer"), cell: (job) => job.customer_name },
    { id: "serial", header: t("jobs.columns.serial"), cell: (job) => (job.serial ? <span className="mono">{job.serial}</span> : null) },
    { id: "due", header: t("jobs.columns.due"), cell: (job) => formatDate(job.due), prefix: t("jobs.columns.due") },
    {
      id: "state",
      header: t("jobs.columns.state"),
      cell: (job) => (
        <>
          <Status kind={JOB_SHAPE[job.state]}>{t(`status.job.${job.state}`)}</Status>
          {job.state === "submitted" && job.accept_by ? <span className="cell-note">{t("money.acceptBy", { date: formatDate(job.accept_by) })}</span> : null}
        </>
      ),
    },
    { id: "firm", header: t("jobs.columns.firm"), cell: (job) => job.firm_name ?? <span className="faint">{t("jobs.uncovered")}</span> },
    ],
    [t],
  );

  return (
    <Page title={t("jobs.title")}>
      <div className="row mb-3">
        <SearchField className="search" aria-label={t("jobs.search")} value={text} onChange={setText} data-search>
          <SearchIcon />
          <Input className="input" placeholder={t("jobs.placeholder")} />
          <kbd aria-hidden="true">{SLASH}</kbd>
        </SearchField>
      </div>
      <div className="chips scroll mb-4">
        <ToggleButtonGroup
          aria-label={t("jobs.filters")}
          className="chips"
          selectionMode="single"
          selectedKeys={search.state ? [search.state] : []}
          onSelectionChange={(selected) => {
            const state = STATES.find((candidate) => selected.has(candidate));
            void navigate({ search: (prev) => ({ ...prev, state }), replace: true });
          }}
        >
          {STATES.map((state) => (
            <ToggleButton key={state} id={state} className="chip">
              {t(`status.job.${state}`)}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
        <span className="chip-sep" aria-hidden="true" />
        <ToggleButton
          className="chip"
          isSelected={search.covered === false}
          onChange={(selected) => void navigate({ search: (prev) => ({ ...prev, covered: selected ? (false as const) : undefined }), replace: true })}
        >
          {t("jobs.uncovered")}
        </ToggleButton>
        <ToggleButton
          className="chip"
          isSelected={search.marked === true}
          onChange={(selected) => void navigate({ search: (prev) => ({ ...prev, marked: selected ? (true as const) : undefined }), replace: true })}
        >
          {t("money.marked")}
        </ToggleButton>
        {search.paket ? (
          <ToggleButton className="chip" isSelected onChange={() => void navigate({ search: (prev) => ({ ...prev, paket: undefined }), replace: true })}>
            {t("jobs.paketFilter")}
          </ToggleButton>
        ) : null}
      </div>

      {jobs.error ? (
        <ErrorState error={jobs.error} onRetry={() => void jobs.refetch()} />
      ) : jobs.isPending ? (
        <div className="card pad stack gap-5" aria-busy="true" aria-label={t("app.loading")}>
          {Array.from({ length: 8 }, (_, index) => (
            <span key={index} className="skeleton" />
          ))}
        </div>
      ) : items.length === 0 ? (
        filtered ? (
          <EmptyState title={t("jobs.none")}>
            <Link to="/desk/auftraege" className="btn">
              {t("jobs.reset")}
            </Link>
          </EmptyState>
        ) : (
          <EmptyState title={t("jobs.empty")}>
            <p>{t("jobs.emptyHint")}</p>
            <Link to="/desk/import" className="btn primary">
              {t("pakete.toImport")}
            </Link>
          </EmptyState>
        )
      ) : (
        <>
          <div className="card table-wrap">
            <Table label={t("jobs.table")} columns={columns} rows={items} rowId={jobId} href={jobHref} />
          </div>
          <div className="row justify-between mt-3">
            <p className="faint m-0 num" role="status">
              {jobs.hasNextPage ? t("jobs.shownMore", { count: items.length }) : t("jobs.shown", { count: items.length })}
            </p>
            {jobs.hasNextPage ? (
              <Button isPending={jobs.isFetchingNextPage} onPress={() => void jobs.fetchNextPage()}>
                {t("jobs.more")}
              </Button>
            ) : null}
          </div>
        </>
      )}
    </Page>
  );
}
