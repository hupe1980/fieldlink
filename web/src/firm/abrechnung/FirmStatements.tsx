import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Page } from "../../ui/Page";
import { EmptyState, ErrorState, Skeleton } from "../../ui/states";
import { sealText, STATEMENT_SHAPE } from "../../ui/statement/parts";
import { Status } from "../../ui/Status";
import { firmStatementsQuery } from "../money";

/** The firm's weekly statements, the newest first. */
export function FirmStatements() {
  const t = useT();
  const list = useQuery(firmStatementsQuery);
  const columns = ["week", "state", "count", "total", "seal", "due", "paid"] as const;
  return (
    <Page title={t("firmMoney.title")} lead={t("firmMoney.lead")}>
      {list.error ? (
        <ErrorState error={list.error} onRetry={() => void list.refetch()} />
      ) : !list.data ? (
        <Skeleton rows={4} />
      ) : list.data.items.length === 0 ? (
        <EmptyState title={t("firmMoney.empty")} />
      ) : (
        <div className="card table-wrap">
          <table className="table stack firm-statements" aria-label={t("firmMoney.table")}>
            <thead>
              <tr>
                {columns.map((column) => (
                  <th key={column} scope="col" className={column === "total" ? "c-money" : undefined}>
                    {t(`statement.columns.${column}`)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {list.data.items.map((row) => (
                <tr key={row.id}>
                  <th scope="row">
                    <Link to="/f/abrechnung/$id" params={{ id: row.id }} className="firm-rowlink">
                      {row.week.label}
                    </Link>
                  </th>
                  <td data-label={t("statement.columns.state")}>
                    <Status kind={STATEMENT_SHAPE[row.state]}>{row.state_label}</Status>
                  </td>
                  <td className="num" data-label={t("statement.columns.count")}>
                    {row.line_count}
                  </td>
                  <td className="num c-money" data-label={t("statement.columns.total")}>
                    {row.total.text}
                  </td>
                  <td className="num" data-label={t("statement.columns.seal")}>
                    {sealText(t, row)}
                  </td>
                  <td className="num" data-label={t("statement.columns.due")}>
                    {formatDate(row.due_on)}
                  </td>
                  <td className="num" data-label={t("statement.columns.paid")}>
                    {row.paid_on ? formatDate(row.paid_on) : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Page>
  );
}
