import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Checkbox, CheckboxGroup, Label } from "react-aria-components";
import { api, call, idempotencyKey } from "../../api/client";
import { DEFECTS } from "../../api/contract";
import { jobQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { Button } from "../../ui/Button";
import { Sheet } from "../../ui/Sheet";
import { problemLine } from "../../ui/states";

/** „Anderer Mangel" needs a description, and accepting takes none: it cannot be reserved. */
const RESERVABLE = DEFECTS.filter((defect) => defect !== "other");

type Props = { job: { id: string; reference: string } | null; onClose: () => void; onDone: (sentence: string) => void };

/** „Abnehmen" for one job, with defects reserved if any. Every list that showed the job is read again. */
export function AcceptDialog({ job, onClose, onDone }: Props) {
  const t = useT();
  const queryClient = useQueryClient();
  const [reserved, setReserved] = useState<string[]>([]);
  const accept = useMutation({
    mutationFn: (id: string) =>
      call(api.POST("/api/v1/jobs/{id}/acceptance", { params: { path: { id } }, headers: idempotencyKey(), body: { decision: "accept", defects: reserved, note: null } })),
    onSuccess: async (next) => {
      queryClient.setQueryData(jobQuery(next.id).queryKey, next);
      setReserved([]);
      onDone(t("acceptance.acceptedDone", { reference: next.reference }));
      await queryClient.invalidateQueries({ predicate: (query) => ["acceptances", "inbox", "jobs", "record", "statements"].includes(String(query.queryKey[0])) && query.queryKey[2] !== job?.id });
    },
    // A job accepted meanwhile reads as it is now.
    onError: () => job && void queryClient.invalidateQueries({ queryKey: jobQuery(job.id).queryKey }),
  });
  const close = () => {
    accept.reset();
    setReserved([]);
    onClose();
  };

  return (
    <Sheet title={job ? t("acceptance.acceptTitle", { reference: job.reference }) : ""} role="alertdialog" isOpen={Boolean(job)} onOpenChange={(open) => !open && close()}>
      <p>{t("acceptance.acceptText")}</p>
      <CheckboxGroup className="field" value={reserved} onChange={setReserved}>
        <Label className="field-label">{t("acceptance.reserve")}</Label>
        <div className="checks">
          {RESERVABLE.map((defect) => (
            <Checkbox key={defect} value={defect} className="check">
              <span className="box" aria-hidden="true" />
              {t(`acceptance.defects.${defect}`)}
            </Checkbox>
          ))}
        </div>
      </CheckboxGroup>
      {accept.error ? (
        <p className="field-error" role="alert">
          {problemLine(t, accept.error)}
        </p>
      ) : null}
      <div className="sheet-actions">
        <Button variant="primary" large isPending={accept.isPending} onPress={() => job && accept.mutate(job.id)}>
          {reserved.length > 0 ? t("acceptance.acceptReserved") : t("acceptance.accept")}
        </Button>
        <Button variant="quiet" large onPress={close}>
          {t("app.back")}
        </Button>
      </div>
    </Sheet>
  );
}
