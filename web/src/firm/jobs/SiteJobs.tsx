import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { FirmJob } from "../../api/contract";
import { useT } from "../../i18n";
import { Button } from "../../ui/Button";
import { ErrorState } from "../../ui/states";
import { siteJobsQuery } from "../queries";
import { AssignSheet } from "./AssignSheet";
import { JobPanel } from "./JobPanel";
import { JobState } from "./state";

export function SiteJobs() {
  const t = useT();
  const jobs = useInfiniteQuery(siteJobsQuery);
  const [detail, setDetail] = useState<FirmJob>();
  const [assign, setAssign] = useState<FirmJob>();
  const [message, setMessage] = useState("");
  const items = jobs.data?.pages.flatMap((page) => page.items) ?? [];
  if (jobs.error) return <ErrorState error={jobs.error} onRetry={() => void jobs.refetch()} />;
  if (!items.length) return null;

  return (
    <section className="mt-4" aria-labelledby="firm-sites">
      <h2 id="firm-sites">{t("firm.jobs.sites")}</h2>
      <p role="status">{message}</p>
      <ul className="card stack pad">
        {items.map((job) => (
          <li key={job.id} className="row justify-between gap-2">
            <Button onPress={() => setDetail(job)}>{job.location_label}{" · "}{job.reference}</Button>
            <JobState job={job} />
            {job.state === "open" || job.state === "assigned" ? (
              <Button onPress={() => setAssign(job)} aria-label={`${t("firm.street.assign")} · ${job.reference}`}>{t("firm.street.assign")}</Button>
            ) : null}
          </li>
        ))}
      </ul>
      {jobs.hasNextPage ? <Button onPress={() => void jobs.fetchNextPage()} isPending={jobs.isFetchingNextPage}>{t("firm.jobs.moreSites")}</Button> : null}
      <JobPanel id={detail?.id} known={detail} onClose={() => setDetail(undefined)} onAssign={() => { setAssign(detail); setDetail(undefined); }} />
      <AssignSheet isOpen={Boolean(assign)} targets={assign ? [assign] : []} street={null} onClose={() => setAssign(undefined)}
        onDone={(sentence) => { setAssign(undefined); setMessage(sentence); }} />
    </section>
  );
}
