import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { akteQuery } from "../../api/money";
import { VisitList } from "../../desk/jobs/Visits";
import { useT } from "../../i18n";
import { AktePending, AkteView } from "./AktePage";
import { Download } from "./Download";

const route = getRouteApi("/desk/auftraege/$id_/akte");

/** The Akte as the Desk reads it: with marks and the bundle to download. */
export function DeskAkte() {
  const t = useT();
  const { id } = route.useParams();
  const query = useQuery(akteQuery(id));
  if (!query.data) return <AktePending query={query} title={t("money.akte")} />;
  const akte = query.data;
  return (
    <>
      <p className="mb-2">
        <Link to="/desk/auftraege/$id" params={{ id }} className="faint">
          {t("akte.toJob")}
        </Link>
      </p>
      <AkteView
        akte={akte}
        isDesk
        visits={<VisitList jobId={akte.job.id} visits={akte.done.visits} allowed={false} />}
        download={<Download jobId={akte.job.id} reference={akte.job.reference} />}
        statementLink={(statement, text) => (
          <Link to="/desk/abrechnung/$id" params={{ id: statement }}>
            {text}
          </Link>
        )}
      />
    </>
  );
}
