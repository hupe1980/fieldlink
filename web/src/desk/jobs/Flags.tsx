import { useQueryClient } from "@tanstack/react-query";
import type { Job } from "../../api/contract";
import { api, call } from "../../api/client";
import { inboxQuery, jobQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { focusOn } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { problemLine } from "../../ui/states";
import { offerUndo, useHidden } from "../../ui/undo";

/** What a person should look at, on top of the job's page, each with „Gesehen" and „Rückgängig". */
export function Flags({ job }: { job: Job }) {
  const t = useT();
  const queryClient = useQueryClient();
  const hidden = useHidden();
  const open = job.flags.filter((flag) => !flag.seen_at && !hidden.has(flag.id));
  // „Gesehen" takes the band away at once; the service hears of it when the undo window closes.
  const seen = (flag: string) => {
    // The band is gone: the job's state is where the reader is now.
    focusOn("job-state");
    offerUndo({
      text: t("visit.seenDone"),
      hides: flag,
      undo: () => undefined,
      commit: (keepalive) =>
        call(api.POST("/api/v1/jobs/{id}/flags/{flag_id}/seen", { params: { path: { id: job.id, flag_id: flag } }, body: {}, keepalive })).then((next) => {
          queryClient.setQueryData(jobQuery(job.id).queryKey, next);
          return queryClient.invalidateQueries({ queryKey: inboxQuery.queryKey });
        }),
      failed: (error) => t("undo.failed", { sentence: problemLine(t, error) }),
    });
  };
  if (open.length === 0) return null;
  return (
    <section aria-label={t("visit.flags")}>
      <ul className="notices">
        {open.map((flag) => (
          <li key={flag.id} className="notice info flag">
            <Icon name="info" className="icon" />
            <span className="flag-text">{flag.sentence}</span>
            <Button onPress={() => seen(flag.id)}>
              {t("visit.seen")}
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}
