import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import type { Job } from "../../api/contract";
import { visitResultQuery } from "../../api/money";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { Button } from "../../ui/Button";
import { Sheet } from "../../ui/Sheet";
import { problemText } from "../../ui/states";

const route = getRouteApi("/desk/auftraege/$id");

/** Every result of a job that was returned and submitted again, the newest last; an earlier one opens as stored. */
export function Results({ job }: { job: Job }) {
  const t = useT();
  const { ergebnis } = route.useSearch();
  const navigate = useNavigate({ from: "/desk/auftraege/$id" });
  const shown = job.results.find((result) => result.visit_id === ergebnis);
  const index = shown ? job.results.indexOf(shown) + 1 : 0;
  const opaque = job.visits.find((visit) => visit.id === ergebnis)?.captures.some((capture) => capture.kind === "opaque");
  const document = useQuery({ ...visitResultQuery(job.id, ergebnis ?? ""), enabled: Boolean(shown) && !opaque });
  if (job.results.length < 2) return null;
  return (
    <section className="card pad" aria-labelledby="job-results">
      <h2 id="job-results" className="mt-0 mb-3">
        {t("money.results")}
      </h2>
      <ol className="results-list">
        {job.results.map((result, at) => (
          <li key={result.visit_id}>
            <span>{t("money.result", { n: at + 1, date: formatDate(result.created_at) })}</span>
            <code className="digest">{result.digest}</code>
            {at < job.results.length - 1 ? (
              <Link to="/desk/auftraege/$id" params={{ id: job.id }} search={{ ergebnis: result.visit_id }} className="btn quiet" aria-label={`${t("money.show")}: ${t("money.result", { n: at + 1, date: formatDate(result.created_at) })}`}>
                {t("money.show")}
              </Link>
            ) : null}
          </li>
        ))}
      </ol>
      <Sheet
        title={shown ? t("money.result", { n: index, date: formatDate(shown.created_at) }) : ""}
        isOpen={Boolean(shown)}
        onOpenChange={(open) => !open && void navigate({ search: (prev) => ({ ...prev, ergebnis: undefined }), replace: true })}
      >
        {shown && opaque ? (
          <>
            <p>{t("visit.deviceRecord")}{" · "}<code>{shown.digest}</code></p>
            <pre>{`curl -s -H "Authorization: Bearer $TOKEN" ${location.origin}/api/v1/jobs/${job.id}/results/${shown.visit_id}`}</pre>
          </>
        ) : document.data ? (
          <pre className="result-json" tabIndex={0}>
            {JSON.stringify(document.data, null, 2)}
          </pre>
        ) : (
          <p className="soft">{document.error ? problemText(t, document.error) : t("app.loading")}</p>
        )}
        <div className="sheet-actions">
          <Button large onPress={() => void navigate({ search: (prev) => ({ ...prev, ergebnis: undefined }), replace: true })}>
            {t("app.close")}
          </Button>
        </div>
      </Sheet>
    </section>
  );
}
