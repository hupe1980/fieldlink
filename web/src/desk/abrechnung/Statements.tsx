import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useMemo, useState } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { statementsQuery } from "../../api/money";
import type { StatementSummary } from "../../api/contract";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { STATEMENT_STATES } from "../../routes/desk/abrechnung/index";
import { Button } from "../../ui/Button";
import { Page } from "../../ui/Page";
import { EmptyState, ErrorState, Skeleton } from "../../ui/states";
import { sealText, STATEMENT_SHAPE } from "../../ui/statement/parts";
import { Select } from "../../ui/Select";
import { Status } from "../../ui/Status";
import { Table, type TableColumn } from "../../ui/Table";

const route = getRouteApi("/desk/abrechnung/");
const ALL = "*";

/** Every firm's weekly statements, the newest week first, filtered by state and firm in the URL. */
export function Statements() {
  const t = useT();
  const search = route.useSearch();
  const navigate = useNavigate({ from: "/desk/abrechnung/" });
  const list = useInfiniteQuery({ ...statementsQuery({ firm: search.firma, state: search.status }), placeholderData: keepPreviousData });
  const items = useMemo(() => list.data?.pages.flatMap((page) => page.items) ?? [], [list.data]);
  // The firms seen stay in the select when a filter hides their rows.
  const [firms, setFirms] = useState<Map<string, string>>(new Map());
  const unseen = items.filter((item) => !firms.has(item.firm));
  if (unseen.length > 0) setFirms(new Map([...firms, ...unseen.map((item) => [item.firm, item.firm_name] as const)]));
  const filtered = Boolean(search.firma || search.status);

  const columns = useMemo<TableColumn<StatementSummary>[]>(
    () => [
      { id: "week", header: t("statement.columns.week"), cell: (row) => <span className="ref">{row.week.label}</span> },
      { id: "firm", header: t("statement.columns.firm"), cell: (row) => row.firm_name, prefix: t("statement.columns.firm") },
      { id: "state", header: t("statement.columns.state"), cell: (row) => <Status kind={STATEMENT_SHAPE[row.state]}>{row.state_label}</Status>, prefix: t("statement.columns.state") },
      { id: "count", header: t("statement.columns.count"), cell: (row) => <span className="num">{row.line_count}</span>, prefix: t("statement.columns.count") },
      { id: "total", header: t("statement.columns.total"), cell: (row) => <span className="num">{row.total.text}</span>, prefix: t("statement.columns.total") },
      { id: "seal", header: t("statement.columns.seal"), cell: (row) => sealText(t, row), prefix: t("statement.columns.seal") },
      { id: "due", header: t("statement.columns.due"), cell: (row) => formatDate(row.due_on), prefix: t("statement.columns.due") },
      { id: "paid", header: t("statement.columns.paid"), cell: (row) => (row.paid_on ? formatDate(row.paid_on) : null), prefix: t("statement.columns.paid") },
      {
        id: "objections",
        header: t("statement.columns.objections"),
        cell: (row) => (row.objections_open > 0 ? <Status kind="mark">{t("statement.open", { count: row.objections_open })}</Status> : null),
        prefix: t("statement.columns.objections"),
      },
    ],
    [t],
  );


  return (
    <Page title={t("statement.title")} lead={t("statement.lead")}>
      <div className="row mb-4 filters">
        <div className="chips scroll">
          <ToggleButtonGroup
            aria-label={t("statement.filters")}
            className="chips"
            selectionMode="single"
            selectedKeys={search.status ? [search.status] : []}
            onSelectionChange={(keys) => {
              const status = STATEMENT_STATES.find((candidate) => keys.has(candidate));
              void navigate({ search: (prev) => ({ ...prev, status }), replace: true });
            }}
          >
            {STATEMENT_STATES.map((state) => (
              <ToggleButton key={state} id={state} className="chip">
                {t(`statement.states.${state}`)}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        </div>
        {firms.size > 1 || search.firma ? (
          <div className="firm-select">
            <Select
              label={t("statement.firm")}
              options={[{ id: ALL, label: t("statement.allFirms") }, ...[...firms].map(([id, name]) => ({ id, label: name }))]}
              value={search.firma ?? ALL}
              onChange={(firma) => void navigate({ search: (prev) => ({ ...prev, firma: firma === ALL ? undefined : firma }), replace: true })}
            />
          </div>
        ) : null}
      </div>

      {list.error ? (
        <ErrorState error={list.error} onRetry={() => void list.refetch()} />
      ) : !list.data ? (
        <Skeleton rows={5} />
      ) : items.length === 0 ? (
        filtered ? (
          <EmptyState title={t("statement.none")}>
            <Link to="/desk/abrechnung" className="btn">
              {t("statement.reset")}
            </Link>
          </EmptyState>
        ) : (
          <EmptyState title={t("statement.empty")} />
        )
      ) : (
        <>
          <div className="card table-wrap">
            <Table label={t("statement.table")} columns={columns} rows={items} rowId={(row) => row.id} href={(row) => `/desk/abrechnung/${encodeURIComponent(row.id)}`} layout="stack" />
          </div>
          {list.hasNextPage ? (
            <div className="row justify-end mt-3">
              <Button isPending={list.isFetchingNextPage} onPress={() => void list.fetchNextPage()}>
                {t("statement.more")}
              </Button>
            </div>
          ) : null}
        </>
      )}
    </Page>
  );
}
