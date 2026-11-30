import { useQuery } from "@tanstack/react-query";
import type { Job } from "../../api/contract";
import { useState } from "react";
import { visitResultQuery } from "../../api/money";
import { useT } from "../../i18n";
import { formatDate } from "../../i18n/format";
import { announce } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { copyText } from "../format";

/** The result as it left: the stored document, a way to copy it, and the command that reads it. */
export function ResultPanel({ job }: { job: Job }) {
  const t = useT();
  const latest = job.results.at(-1);
  const opaque = job.visits.find((visit) => visit.id === latest?.visit_id)?.captures.some((capture) => capture.kind === "opaque");
  const result = useQuery({ ...visitResultQuery(job.id, latest?.visit_id ?? ""), enabled: Boolean(latest) && !opaque });
  const [note, setNote] = useState<string>();
  if (!latest) return null;
  const text = result.data ? JSON.stringify(result.data, null, 2) : null;
  const command = `curl -s -H "Authorization: Bearer $TOKEN" ${location.origin}/api/v1/jobs/${job.id}/results/${latest.visit_id}`;

  async function copy() {
    if (!text) return;
    const said = t((await copyText(text)) ? "visit.copied" : "visit.copyFailed");
    setNote(said);
    announce(said);
  }

  return (
    <section className="card pad" aria-labelledby="job-result">
      <div className="row justify-between mb-2">
        <h2 id="job-result" className="m-0">
          {t("visit.result")}
        </h2>
        <div className="row gap-2">
          {note ? <span className="faint">{note}</span> : null}
          {!opaque ? (
            <Button isDisabled={!text} onPress={() => void copy()}>{t("visit.copy")}</Button>
          ) : null}
        </div>
      </div>
      <p className="soft mt-0 mb-3 num">{t("visit.resultLine", { date: formatDate(latest.created_at), shape: latest.shape })}</p>
      <dl className="code">
        <dd>
          {opaque ? (
            <p>{t("visit.deviceRecord")}{" · "}<code>{latest.digest}</code></p>
          ) : text ? (
            <pre className="result-json" tabIndex={0} aria-label={t("visit.result")}>
              {text}
            </pre>
          ) : (
            <p className="soft m-0">{result.error ? t("visit.resultFailed") : t("app.loading")}</p>
          )}
        </dd>
        <dt>{t("visit.curl")}</dt>
        <dd>
          <pre>{command}</pre>
        </dd>
      </dl>
    </section>
  );
}
