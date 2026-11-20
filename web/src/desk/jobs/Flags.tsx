import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { Job } from "../../api/contract";
import { api, call } from "../../api/client";
import { inboxQuery, jobQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { announce, focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { shapes } from "../../ui/icons";
import { problemLine } from "../../ui/states";

/** What a person should look at, on top of the job's page, each with „Gesehen". */
export function Flags({ job }: { job: Job }) {
  const t = useT();
  const queryClient = useQueryClient();
  const open = job.flags.filter((flag) => !flag.seen_at);
  const seen = useMutation({
    mutationFn: (flag: string) => call(api.POST("/api/v1/jobs/{id}/flags/{flag_id}/seen", { params: { path: { id: job.id, flag_id: flag } }, body: {} })),
    onSuccess: (next) => {
      queryClient.setQueryData(jobQuery(job.id).queryKey, next);
      void queryClient.invalidateQueries({ queryKey: inboxQuery.queryKey });
      announce(t("visit.seenDone"));
      // The band is gone: the job's state is where the reader is now.
      focusOn("job-state");
    },
  });
  const Mark = shapes.mark;
  if (open.length === 0) return null;
  return (
    <section aria-label={t("visit.flags")}>
      <ul className="notices">
        {open.map((flag) => (
          <li key={flag.id} className="notice warn flag">
            <Mark />
            <span className="flag-text">{flag.sentence}</span>
            <Button isPending={seen.isPending && seen.variables === flag.id} onPress={() => seen.mutate(flag.id)}>
              {t("visit.seen")}
            </Button>
          </li>
        ))}
      </ul>
      {seen.error ? (
        <p className="field-error" role="alert">
          {problemLine(t, seen.error)}
        </p>
      ) : null}
    </section>
  );
}
