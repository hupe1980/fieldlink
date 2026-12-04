import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { FieldError, Label, Radio, RadioGroup } from "react-aria-components";
import { api, call, type Schemas } from "../../api/client";
import { ApiProblem } from "../../api/problem";
import { useT } from "../../i18n";
import { announce } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import { Sheet } from "../../ui/Sheet";
import { problemText } from "../../ui/states";

type Visit = Schemas["VisitView"];
type Party = Schemas["PartyCode"];

const MAX_NOTE = 500;
const PARTIES: readonly Party[] = ["customer", "firm", "client", "nobody"];

/** What a dispute or its resolution changes: the job, its Akte, the lists and the statements. */
function useRefresh() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ predicate: (query) => ["jobs", "record", "statements", "inbox"].includes(String(query.queryKey[0])) });
}

/** The dialog a dispute action opens, or none. */
export type DisputeAction = { kind: "dispute" | "resolve"; visit: Visit } | null;

/** „Widerspruch erfassen" and „Klären" for a failed visit of a job. */
export function DisputeSheets({ action, onClose }: { action: DisputeAction; onClose: () => void }) {
  const t = useT();
  const title = action ? t(action.kind === "dispute" ? "visit.disputeTitle" : "visit.resolveTitle", { n: action.visit.attempt }) : "";
  return (
    <Sheet title={title} isOpen={Boolean(action)} onOpenChange={(open) => !open && onClose()}>
      {action?.kind === "dispute" ? <DisputeForm visit={action.visit} onClose={onClose} /> : null}
      {action?.kind === "resolve" ? <ResolveForm visit={action.visit} onClose={onClose} /> : null}
    </Sheet>
  );
}

function DisputeForm({ visit, onClose }: { visit: Visit; onClose: () => void }) {
  const t = useT();
  const refresh = useRefresh();
  const [note, setNote] = useState("");
  const [tooLong, setTooLong] = useState(false);
  const send = useMutation({
    mutationFn: () => call(api.POST("/api/v1/visits/{id}/dispute", { params: { path: { id: visit.id } }, body: { note: note.trim() || null } })),
    onSuccess: async () => {
      announce(t("visit.disputeDone", { n: visit.attempt }));
      onClose();
      await refresh();
    },
    // `wrong-state`: the visit landed on a statement meanwhile; the page shows it as it is now.
    onError: (error) => error instanceof ApiProblem && error.code === "wrong-state" && void refresh(),
  });
  const noteFault = send.error instanceof ApiProblem ? send.error.faults.find((fault) => fault.field === "/note")?.sentence : undefined;

  function submit(event: FormEvent) {
    event.preventDefault();
    if (send.isPending) return;
    const long = note.trim().length > MAX_NOTE;
    setTooLong(long);
    if (!long) send.mutate();
  }

  return (
    <form className="grid gap-4" noValidate onSubmit={submit}>
      <p className="m-0">{t("visit.disputeText")}</p>
      <Field
        label={t("visit.disputeNote")}
        multiline
        value={note}
        onChange={setNote}
        hint={t("visit.disputeNoteHint", { count: note.length })}
        error={tooLong ? t("visit.disputeTooLong") : noteFault}
      />
      {send.error && !noteFault ? (
        <p className="field-error" role="alert">
          {problemText(t, send.error)}
        </p>
      ) : null}
      <div className="sheet-actions">
        <Button type="submit" variant="primary" large isPending={send.isPending}>
          {t("visit.disputeSubmit")}
        </Button>
        <Button variant="quiet" large onPress={onClose}>
          {t("app.back")}
        </Button>
      </div>
    </form>
  );
}

function ResolveForm({ visit, onClose }: { visit: Visit; onClose: () => void }) {
  const t = useT();
  const refresh = useRefresh();
  const [party, setParty] = useState<Party | "">("");
  const [tried, setTried] = useState(false);
  const send = useMutation({
    mutationFn: (responsible: Party) => call(api.POST("/api/v1/visits/{id}/resolution", { params: { path: { id: visit.id } }, body: { responsible } })),
    onSuccess: async (resolved) => {
      announce(t("visit.resolveDone", { n: visit.attempt, party: resolved.responsible?.label ?? "" }));
      onClose();
      await refresh();
    },
    onError: (error) => error instanceof ApiProblem && error.code === "wrong-state" && void refresh(),
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    setTried(true);
    if (party && !send.isPending) send.mutate(party);
  }

  return (
    <form className="grid gap-4" noValidate onSubmit={submit}>
      {visit.responsible ? <p className="m-0">{t("visit.resolveText", { party: visit.responsible.label })}</p> : null}
      {visit.dispute?.note ? <blockquote className="quote">{visit.dispute.note}</blockquote> : null}
      <RadioGroup className="field" value={party} onChange={(value) => setParty(value as Party)} isInvalid={tried && !party}>
        <Label className="field-label">{t("visit.resolveWho")}</Label>
        {PARTIES.map((code) => (
          <Radio key={code} value={code} className="radio">
            {t(`visit.parties.${code}`)}
          </Radio>
        ))}
        <FieldError className="field-error">{t("visit.resolveMissing")}</FieldError>
      </RadioGroup>
      {send.error ? (
        <p className="field-error" role="alert">
          {problemText(t, send.error)}
        </p>
      ) : null}
      <div className="sheet-actions">
        <Button type="submit" variant="primary" large isPending={send.isPending}>
          {t("visit.resolve")}
        </Button>
        <Button variant="quiet" large onPress={onClose}>
          {t("app.back")}
        </Button>
      </div>
    </form>
  );
}
