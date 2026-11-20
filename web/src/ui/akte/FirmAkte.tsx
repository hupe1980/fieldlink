import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { firmAkteQuery } from "../../firm/money";
import { VisitBlock } from "../../firm/jobs/VisitBlock";
import { useT } from "../../i18n";
import { AktePending, AkteView } from "./AktePage";

const route = getRouteApi("/f/akte/$id");

/** The Akte as the firm reads it: no marks, no download. */
export function FirmAkte() {
  const t = useT();
  const { id } = route.useParams();
  const query = useQuery(firmAkteQuery(id));
  if (!query.data) return <AktePending query={query} title={t("money.akte")} />;
  const akte = query.data;
  return (
    <AkteView
      akte={akte}
      isDesk={false}
      visits={
        <ul className="firm-visits">
          {[...akte.done.visits].reverse().map((visit) => (
            <VisitBlock key={visit.id} job={akte.job.id} visit={visit} />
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
