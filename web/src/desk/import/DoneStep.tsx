import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { Schemas } from "../../api/client";
import { useT } from "../../i18n";
import { formatDate, lastDay } from "../../i18n/format";
import { announce } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { problemLine } from "../../ui/states";
import { Status } from "../../ui/Status";
import { paketLine, useCallOff } from "../pakete/paket";

type Paket = Schemas["Paket"];

function PaketCard({ paket: proposed }: { paket: Paket }) {
  const t = useT();
  const callOff = useCallOff();
  const paket = callOff.data ?? proposed;
  return (
    <li className="card paket-card">
      <h3>
        <Link to="/desk/pakete/$id" params={{ id: paket.id }}>
          {paket.firm_name}
        </Link>
      </h3>
      <p className="soft">{paketLine(t, paket)}</p>
      {callOff.error ? (
        <p className="field-error" role="alert">
          {problemLine(t, callOff.error)}
        </p>
      ) : null}
      {paket.state === "proposed" ? (
        <div>
          <Button
            variant="primary"
            isPending={callOff.isPending}
            onPress={() => callOff.mutate(paket.id, { onSuccess: (next) => announce(t("pakete.announceCalledOff", { due: formatDate(lastDay(next.answer_due ?? "")) })) })}
          >
            {t("pakete.callOff")}
          </Button>
        </div>
      ) : (
        <p className="row">
          <Status kind="wait">{t("status.paket.offered")}</Status>
          <span className="soft">{t("pakete.answerDue", { due: formatDate(lastDay(paket.answer_due ?? "")) })}</span>
        </p>
      )}
    </li>
  );
}

/** What the import made: the count, and the Pakete it proposes, each ready to call off. */
export function DoneStep({ id }: { id: string }) {
  const t = useT();
  // The commit's answer is not readable again; after a reload the page says only that the import is closed.
  const queryClient = useQueryClient();
  const key = ["arrivals", id, "result"];
  const { data: result } = useQuery({ queryKey: key, queryFn: () => queryClient.getQueryData<Schemas["ArrivalResult"]>(key) ?? null, staleTime: Infinity });
  const pakete = result?.packages ?? [];
  return (
    <section>
      <h2 id="import-step" tabIndex={-1} className="result">
        {result ? t("import.done", { count: result.summary.created }) : t("import.closed")}
      </h2>
      {result ? (
        <>
          <h3 className="mt-6 mb-3">{t("import.proposed")}</h3>
          {pakete.length === 0 ? (
            <p className="soft">{t("import.noPakete")}</p>
          ) : (
            <ul className="cards">
              {pakete.map((paket) => (
                <PaketCard key={paket.id} paket={paket} />
              ))}
            </ul>
          )}
        </>
      ) : null}
      <div className="actions">
        <Link to="/desk/auftraege" className="btn">
          {t("import.toJobs")}
        </Link>
        {result ? null : (
          <Link to="/desk/pakete" className="btn">
            {t("import.toPakete")}
          </Link>
        )}
        <Link to="/desk/import" className="btn quiet">
          {t("import.again")}
        </Link>
      </div>
    </section>
  );
}
