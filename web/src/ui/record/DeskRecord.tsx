import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { recordQuery } from "../../api/money";
import { VisitList } from "../../desk/jobs/Visits";
import { useT } from "../../i18n";
import { RecordPending, RecordView } from "./RecordPage";
import { Download } from "./Download";

const route = getRouteApi("/desk/auftraege/$id_/akte");

/** The Akte as the Desk reads it: with marks and the bundle to download. */
export function DeskRecord() {
  const t = useT();
  const { id } = route.useParams();
  const query = useQuery(recordQuery(id));
  if (!query.data) return <RecordPending query={query} title={t("money.record")} />;
  const record = query.data;
  return (
    <>
      <p className="mb-2">
        <Link to="/desk/auftraege/$id" params={{ id }} className="faint">
          {t("record.toJob")}
        </Link>
      </p>
      <RecordView
        record={record}
        isDesk
        visits={<VisitList jobId={record.job.id} visits={record.done.visits} allowed={false} />}
        download={<Download jobId={record.job.id} reference={record.job.reference} />}
        statementLink={(statement, text) => (
          <Link to="/desk/abrechnung/$id" params={{ id: statement }}>
            {text}
          </Link>
        )}
      />
    </>
  );
}
