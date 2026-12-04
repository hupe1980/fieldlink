import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { firmRecordQuery } from "../../firm/money";
import { VisitBlock } from "../../firm/jobs/VisitBlock";
import { useT } from "../../i18n";
import { RecordPending, RecordView } from "./RecordPage";

const route = getRouteApi("/f/akte/$id");

/** The Akte as the firm reads it: no marks, no download. */
export function FirmRecord() {
  const t = useT();
  const { id } = route.useParams();
  const query = useQuery(firmRecordQuery(id));
  if (!query.data) return <RecordPending query={query} title={t("money.record")} />;
  const record = query.data;
  return (
    <RecordView
      record={record}
      isDesk={false}
      visits={
        <ul className="firm-visits">
          {[...record.done.visits].reverse().map((visit) => (
            <VisitBlock key={visit.id} job={record.job.id} visit={visit} />
          ))}
        </ul>
      }
      download={null}
      statementLink={(statement, text) => (
        <Link to="/f/abrechnung/$id" params={{ id: statement }}>
          {text}
        </Link>
      )}
    />
  );
}
