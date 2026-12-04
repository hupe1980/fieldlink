import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Checkbox, CheckboxGroup, FieldError, Label } from "react-aria-components";
import { api, call, idempotencyKey } from "../../api/client";
import { DEFECTS, type Job } from "../../api/contract";
import { ApiProblem } from "../../api/problem";
import { jobQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import { Sheet } from "../../ui/Sheet";
import { problemText } from "../../ui/states";

const MAX_NOTE = 500;
type Faults = { defects?: string | undefined; note?: string | undefined; other?: string | undefined };

type Props = { job: Pick<Job, "id" | "reference" | "firm_name"> | null; onClose: () => void; onDone: (sentence: string) => void };

/** „Mangel melden": the defects, a description, and the job goes back to its firm for rework. */
export function ObjectSheet({ job, onClose, onDone }: Props) {
  const t = useT();
  const queryClient = useQueryClient();
  const [defects, setDefects] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const [faults, setFaults] = useState<Faults>({});
  const send = useMutation({
    mutationFn: (id: string) =>
      call(api.POST("/api/v1/jobs/{id}/acceptance", { params: { path: { id } }, headers: idempotencyKey(), body: { decision: "object", defects, note: note.trim() || null } })),
    onSuccess: async (next) => {
      queryClient.setQueryData(jobQuery(next.id).queryKey, next);
      setDefects([]);
      setNote("");
      onDone(t("acceptance.returnedDone", { reference: next.reference, firm: next.firm_name ?? "" }));
      await queryClient.invalidateQueries({ predicate: (query) => ["acceptances", "inbox", "jobs", "record"].includes(String(query.queryKey[0])) && query.queryKey[2] !== next.id });
    },
    onError: (error) => {
      const at = (prefix: string) => (error instanceof ApiProblem ? error.faults.find((fault) => fault.field.startsWith(prefix))?.sentence : undefined);
      const found = { defects: at("/defects"), note: at("/note") };
      setFaults(found.defects || found.note ? found : { other: problemText(t, error) });
      // `wrong-state`: the job is no longer waiting; the page shows it as it is now.
      if (job && error instanceof ApiProblem && error.code === "wrong-state") void queryClient.invalidateQueries({ queryKey: jobQuery(job.id).queryKey });
    },
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!job || send.isPending) return;
    const found: Faults = {
      defects: defects.length === 0 ? t("acceptance.noDefect") : undefined,
      note: note.length > MAX_NOTE ? t("acceptance.tooLong") : defects.includes("other") && !note.trim() ? t("acceptance.noNote") : undefined,
    };
    setFaults(found);
    if (found.defects || found.note) return;
    send.mutate(job.id);
  }
  const close = () => {
    setFaults({});
    send.reset();
    onClose();
  };

  return (
    <Sheet title={t("acceptance.objectTitle")} isOpen={Boolean(job)} onOpenChange={(open) => !open && close()}>
      <form className="grid gap-4" noValidate onSubmit={submit}>
        <CheckboxGroup className="field" value={defects} onChange={setDefects} isInvalid={Boolean(faults.defects)}>
          <Label className="field-label">{t("acceptance.what")}</Label>
          <div className="checks">
            {DEFECTS.map((defect) => (
              <Checkbox key={defect} value={defect} className="check">
                <span className="box" aria-hidden="true" />
                {t(`acceptance.defects.${defect}`)}
              </Checkbox>
            ))}
          </div>
          <FieldError className="field-error">{faults.defects}</FieldError>
        </CheckboxGroup>
        <Field
          label={t("acceptance.note")}
          multiline
          value={note}
          onChange={setNote}
          hint={`${t("acceptance.noteHint")} ${t("acceptance.noteCount", { count: note.length })}`}
          error={faults.note}
        />
        <p className="soft">{t("acceptance.goesTo", { firm: job?.firm_name ?? "" })}</p>
        {faults.other ? (
          <p className="field-error" role="alert">
            {faults.other}
          </p>
        ) : null}
        <div className="sheet-actions">
          <Button type="submit" variant="primary" large isPending={send.isPending}>
            {t("acceptance.returnIt")}
          </Button>
          <Button variant="quiet" large onPress={close}>
            {t("app.back")}
          </Button>
        </div>
      </form>
    </Sheet>
  );
}
