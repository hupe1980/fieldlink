// „Ist es fertig?" in the page, by the function the service decides with, after
// every change of the draft.
import { useEffect, useMemo, useState } from "react";
import { complete, loadDomain, type Completeness } from "./domain";
import type { Draft } from "./draft";
import { evidenceOf, factsOf } from "./evidence";
import { useCatalog, type Home, type JobDetail } from "./queries";

export type Decided =
  /** The module or the catalogue is on its way. */
  | { state: "deciding" }
  | { state: "decided"; answer: Completeness }
  /** The module could not be fetched or would not answer; `retry` asks again. */
  | { state: "failed"; retry: () => void };

/** The answer for the job's draft; `null` while no visit is open. */
export function useCompleteness(job: JobDetail, draft: Draft, home: Home): Decided | null {
  const started = job.state === "started";
  const catalog = useCatalog(started ? job.catalog_version : null);
  const [tries, setTries] = useState(0);
  const [decided, setDecided] = useState<{ of: string; answer: Completeness | null } | null>(null);
  const files = catalog.data?.files;
  const request = useMemo(() => (started ? JSON.stringify({ job: job.job_type, facts: factsOf(job), evidence: evidenceOf(job, draft, home.keep_reasons) }) : null), [started, job, draft, home.keep_reasons]);

  useEffect(() => {
    if (!request || !files) return;
    let live = true;
    const { job: type, facts, evidence } = JSON.parse(request) as { job: string; facts: unknown; evidence: unknown };
    complete(files, type, facts, evidence).then(
      (answer) => live && setDecided({ of: request, answer }),
      () => live && setDecided({ of: request, answer: null }),
    );
    return () => {
      live = false;
    };
  }, [request, files, tries]);

  if (!request) return null;
  const retry = () => {
    void loadDomain().catch(() => undefined);
    void catalog.reload();
    setTries((count) => count + 1);
  };
  if (catalog.error && !files) return { state: "failed", retry };
  if (!decided || decided.of !== request) return { state: "deciding" };
  return decided.answer ? { state: "decided", answer: decided.answer } : { state: "failed", retry };
}
