import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { api, call, idempotencyKey, type Schemas } from "../../api/client";
import { checkQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { ErrorState, problemText } from "../../ui/states";
import { faultLine, resultSentence, totals, uncoveredSentence } from "./sentences";

type Row = Schemas["RowResult"];

function Group({ title, rows }: { title: string; rows: readonly Row[] }) {
  const t = useT();
  if (rows.length === 0) return null;
  return (
    <>
      <div className="group-head">
        <h3>{title}</h3>
        <span className="faint num">{rows.length}</span>
      </div>
      <ul className="list card">
        {rows.flatMap((row) =>
          (row.faults.length > 0 ? row.faults : [undefined]).map((fault, index) => {
            const line = faultLine(t, row, fault);
            return (
              <li key={`${row.row ?? row.reference}-${index}`} className="fault">
                <span className="where">
                  <b className="num">{line.row}</b>
                  {line.header ? ` · ${line.header} · ` : null}
                  {line.header ? <span className="value">{line.value}</span> : null}
                </span>
                <span>{line.sentence}</span>
              </li>
            );
          }),
        )}
      </ul>
    </>
  );
}

/** Save what the service wrote as a file, without leaving the page. */
function saveAs(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  URL.revokeObjectURL(url);
}

/** The result as a sentence, then only the rows that need a person. Nothing is stored yet. */
export function CheckStep({ id }: { id: string }) {
  const t = useT();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const check = useQuery(checkQuery(id));
  const result = check.data;
  const sentence = result ? resultSentence(t, result.summary) : null;

  useEffect(() => {
    if (!sentence) return;
    announce(sentence);
    focusOn("import-step");
  }, [sentence]);

  const commit = useMutation({
    mutationFn: () => call(api.POST("/api/v1/arrivals/{id}/commit", { params: { path: { id }, header: idempotencyKey() } })),
    onSuccess: async (committed) => {
      queryClient.setQueryData(["arrivals", id, "result"], committed);
      await queryClient.invalidateQueries();
      await navigate({ to: "/desk/import", search: { arrival: id, step: "done" } });
      focusOn("import-step");
    },
  });
  const errors = useMutation({
    mutationFn: () => call(api.GET("/api/v1/arrivals/{id}/errors.csv", { params: { path: { id } }, parseAs: "blob" })),
    onSuccess: (blob) => saveAs(blob as unknown as Blob, t("import.errorFile")),
  });

  if (check.error) {
    return (
      <ErrorState error={check.error} onRetry={() => void check.refetch()}>
        <Link to="/desk/import" search={{ arrival: id }} className="btn">
          {t("import.mapping")}
        </Link>
      </ErrorState>
    );
  }
  if (!result || !sentence) {
    return (
      <section aria-busy="true">
        <p className="result soft">{t("import.checking")}</p>
        <div className="card pad stack gap-4 mt-5">
          <span className="skeleton" />
          <span className="skeleton" />
          <span className="skeleton" />
        </div>
      </section>
    );
  }

  const { ready, need } = totals(result.summary);
  const uncovered = uncoveredSentence(t, result);
  const failure = commit.error ?? errors.error;

  return (
    <section>
      <h2 id="import-step" tabIndex={-1} className="result">
        {sentence}
      </h2>
      <p className="soft mt-2">{t("import.existing", { count: result.summary.existing })}</p>

      {uncovered ? (
        <p className="notice mt-4">
          <Icon name="info" className="icon" />
          {uncovered}
        </p>
      ) : null}

      <Group title={t("import.faults")} rows={result.rows.filter((row) => row.outcome === "refused")} />
      <Group title={t("import.conflicts")} rows={result.rows.filter((row) => row.outcome === "conflict")} />
      {result.truncated ? <p className="faint mt-2">{t("import.truncated")}</p> : null}
      {need > 0 ? <p className="soft mt-4 max-w-[66ch]">{t("import.fix")}</p> : null}

      {failure ? (
        <p className="notice critical mt-4" role="alert">
          {problemText(t, failure)}
        </p>
      ) : null}
      <div className="actions">
        {ready > 0 ? (
          <Button variant="primary" isPending={commit.isPending} onPress={() => commit.mutate()}>
            {t("import.commit", { count: ready })}
          </Button>
        ) : (
          <p className="soft m-0">{t("import.nothing")}</p>
        )}
        {need > 0 ? (
          <Button isPending={errors.isPending} onPress={() => errors.mutate()}>
            {t("import.errorList")}
          </Button>
        ) : null}
        <Link to="/desk/import" search={{ arrival: id }} className="btn quiet">
          {t("import.mapping")}
        </Link>
      </div>
    </section>
  );
}
