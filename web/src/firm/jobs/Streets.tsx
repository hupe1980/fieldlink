import { useQuery, useSuspenseQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Page } from "../../ui/Page";
import { Status } from "../../ui/Status";
import { EmptyState, ErrorState, Skeleton } from "../../ui/states";
import { SiteJobs } from "./SiteJobs";
import { firmHomeQuery, firmStreetsQuery } from "../queries";

/** The firm's jobs by street, with what is open, assigned, done and failed in each. */
export function Streets() {
  const t = useT();
  const { data: home } = useSuspenseQuery(firmHomeQuery);
  const streets = useQuery(firmStreetsQuery);
  const columns = ["postcode", "street", "open", "assigned", "done", "failed", "due"] as const;
  const counts = ["open", "assigned", "done", "failed"] as const;

  return (
    <Page title={t("firm.jobs.title")} lead={<span className="num">{t("firm.jobs.counts", home.counts)}</span>}>
      {streets.error ? (
        <ErrorState error={streets.error} onRetry={() => void streets.refetch()} />
      ) : !streets.data ? (
        <Skeleton rows={5} />
      ) : streets.data.items.length === 0 ? (
        Object.values(home.counts).every((count) => count === 0) ? <EmptyState title={t("firm.jobs.empty")} /> : null
      ) : (
        <div className="card">
          <table className="table firm-table firm-streets" role="table" aria-label={t("firm.jobs.table")}>
            <thead role="rowgroup">
              <tr role="row">
                {columns.map((column) => (
                  <th key={column} role="columnheader" scope="col">
                    {t(`firm.jobs.columns.${column}`)}
                  </th>
                ))}
                <th role="columnheader" scope="col">
                  <span className="sr-only">{t("firm.jobs.columns.action")}</span>
                </th>
              </tr>
            </thead>
            <tbody role="rowgroup">
              {streets.data.items.map((street) => {
                const params = { postcode: street.postcode, street: street.street };
                const assignable = street.open > 0;
                return (
                  <tr key={`${street.postcode} ${street.street}`} role="row">
                    <td role="cell" className="c-plz num">
                      {street.postcode}
                    </td>
                    <td role="cell" className="c-street">
                      <Link to="/f/strasse/$postcode/$street" params={params} className="firm-rowlink">
                        {street.street}
                      </Link>
                      {/* The office calls these households before it plans the street. */}
                      {street.wishes > 0 ? (
                        <span className="block">
                          <Status kind="mark">{t("firm.jobs.wishes", { count: street.wishes })}</Status>
                        </span>
                      ) : null}
                    </td>
                    {counts.map((count) => (
                      <td key={count} role="cell" className="c-count num" data-label={t(`firm.jobs.columns.${count}`)} {...(street[count] === 0 ? { "data-zero": "" } : {})}>
                        {street[count]}
                      </td>
                    ))}
                    <td role="cell" className="c-due num" data-label={t("firm.jobs.columns.due")}>
                      {street.earliest_due ? formatDate(street.earliest_due) : null}
                    </td>
                    <td role="cell" className="c-action">
                      {assignable ? (
                        <Link to="/f/strasse/$postcode/$street" params={params} search={{ zuteilen: "strasse" }} className="btn" aria-label={t("firm.jobs.assignStreetNamed", { street: street.street })}>
                          {t("firm.jobs.assignStreet")}
                        </Link>
                      ) : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      <SiteJobs />
    </Page>
  );
}
