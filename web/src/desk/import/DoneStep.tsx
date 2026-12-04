import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { Schemas } from "../../api/client";
import { useT } from "../../i18n";
import { formatDate, lastDay } from "../../i18n/format";
import { announce } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { problemLine } from "../../ui/states";
import { Status } from "../../ui/Status";
import { packageLine, useCallOff } from "../packages/package";

type Package = Schemas["Package"];

function PackageCard({ package: proposed }: { package: Package }) {
  const t = useT();
  const callOff = useCallOff();
  const pkg = callOff.data ?? proposed;
  return (
    <li className="card package-card">
      <h3>
        <Link to="/desk/pakete/$id" params={{ id: pkg.id }}>
          {pkg.firm_name}
        </Link>
      </h3>
      <p className="soft">{packageLine(t, pkg)}</p>
      {callOff.error ? (
        <p className="field-error" role="alert">
          {problemLine(t, callOff.error)}
        </p>
      ) : null}
      {pkg.state === "proposed" ? (
        <div>
          <Button
            variant="primary"
            isPending={callOff.isPending}
            onPress={() => callOff.mutate(pkg.id, { onSuccess: (next) => announce(t("packages.announceCalledOff", { due: formatDate(lastDay(next.answer_due ?? "")) })) })}
          >
            {t("packages.callOff")}
          </Button>
        </div>
      ) : (
        <p className="row">
          <Status kind="wait">{t("status.package.offered")}</Status>
          <span className="soft">{t("packages.answerDue", { due: formatDate(lastDay(pkg.answer_due ?? "")) })}</span>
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
  const packages = result?.packages ?? [];
  return (
    <section>
      <h2 id="import-step" tabIndex={-1} className="result">
        {result ? t("import.done", { count: result.summary.created }) : t("import.closed")}
      </h2>
      {result ? (
        <>
          <h3 className="mt-6 mb-3">{t("import.proposed")}</h3>
          {packages.length === 0 ? (
            <p className="soft">{t("import.noPackages")}</p>
          ) : (
            <ul className="cards">
              {packages.map((pkg) => (
                <PackageCard key={pkg.id} package={pkg} />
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
            {t("import.toPackages")}
          </Link>
        )}
        <Link to="/desk/import" className="btn quiet">
          {t("import.again")}
        </Link>
      </div>
    </section>
  );
}
