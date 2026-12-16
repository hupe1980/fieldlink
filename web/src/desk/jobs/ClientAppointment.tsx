import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { api, call, type Schemas } from "../../api/client";
import { ApiProblem } from "../../api/problem";
import { jobQuery } from "../../api/queries";
import { useT } from "../../i18n";
import { formatAgreed, formatDate, formatWeekday, formatWish } from "../../i18n/format";
import { announce } from "../../ui/announce";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import { Sheet } from "../../ui/Sheet";
import { problemText } from "../../ui/states";

type Job = Schemas["Job"];
type Slot = "time" | "morning" | "afternoon" | "day";
const OPEN = new Set<Job["state"]>(["created", "offered", "placed", "unplaced"]);

/** The window the Auftraggeber agreed with its customer, the household's wish it owes an answer, and „Termin bestätigen". */
export function ClientAppointment({ job }: { job: Job }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const agreed = job.agreed?.basis === "client" ? job.agreed : null;
  const wish = job.day_request;
  const changeable = OPEN.has(job.state) && !job.visit_open;
  return (
    <section className="card pad stack gap-3" aria-labelledby="job-client-appointment">
      <h2 id="job-client-appointment" className="m-0">
        {t("client.title")}
      </h2>
      <p className="m-0">{agreed ? t("client.current", { slot: formatAgreed(agreed), revision: agreed.revision ?? 0 }) : t("client.none")}</p>
      <p className="soft m-0">{t("client.lead")}</p>
      {wish ? (
        <div className="notice m-0">
          <span>
            <strong>{t("household.wish", { days: formatWish(wish) })}</strong>
            <span className="soft block">{t("client.wishAt", { date: formatDate(wish.created_at) })}</span>
          </span>
        </div>
      ) : null}
      {changeable ? (
        <Button variant={wish || !agreed ? "primary" : "default"} onPress={() => setOpen(true)}>
          {t("client.confirm")}
        </Button>
      ) : null}
      <Sheet title={t("client.confirm")} isOpen={open} onOpenChange={setOpen}>
        {open ? <ConfirmForm job={job} onDone={() => setOpen(false)} /> : null}
      </Sheet>
    </section>
  );
}

function ConfirmForm({ job, onDone }: { job: Job; onDone: () => void }) {
  const t = useT();
  const queryClient = useQueryClient();
  const window = job.policy.window;
  const wished = job.day_request?.days ?? [];
  const agreed = job.agreed?.basis === "client" ? job.agreed : null;
  const revision = (agreed?.revision ?? 0) + 1;
  // The wish is what the household asked for: its first day and half come first.
  const [day, setDay] = useState(wished[0] ?? agreed?.on ?? "");
  const [slot, setSlot] = useState<Slot>(window ? "time" : (job.day_request?.half_day ?? (agreed?.half_day ? agreed.half_day : agreed?.from ? "time" : "day")));
  const [from, setFrom] = useState(agreed?.from ?? "08:00");
  const [until, setUntil] = useState(agreed?.until ?? "10:00");
  const [faults, setFaults] = useState<{ day?: string | undefined; from?: string | undefined; other?: string | undefined }>({});
  const send = useMutation({
    mutationFn: () =>
      call(
        api.PUT("/api/v1/jobs/{id}/appointment", {
          params: { path: { id: job.id } },
          body: {
            revision,
            day,
            ...(slot === "time" ? { from, until } : {}),
            ...(slot === "morning" || slot === "afternoon" ? { half_day: slot } : {}),
          },
        }),
      ),
    onSuccess: async (next) => {
      queryClient.setQueryData(jobQuery(next.id).queryKey, next);
      announce(t("client.done", { slot: next.agreed ? formatAgreed(next.agreed) : "", revision }));
      onDone();
      await queryClient.invalidateQueries({ predicate: (query) => query.queryKey[0] === "jobs" && query.queryKey[2] !== next.id });
    },
    onError: async (error) => {
      const at = (prefix: string) => (error instanceof ApiProblem ? error.faults.find((fault) => fault.field.startsWith(prefix))?.sentence : undefined);
      const found = { day: at("/day"), from: at("/from") };
      setFaults(found.day || found.from ? found : { other: problemText(t, error) });
      // Someone else confirmed meanwhile: the page shows what stands now, and the next try counts from it.
      if (error instanceof ApiProblem && (error.code === "conflict" || error.code === "wrong-state")) await queryClient.invalidateQueries({ queryKey: jobQuery(job.id).queryKey });
    },
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (send.isPending) return;
    if (!day) return setFaults({ day: t("client.dayMissing") });
    send.mutate();
  };
  const slots: Slot[] = window ? ["time"] : ["time", "morning", "afternoon", "day"];

  return (
    <form className="grid gap-4" noValidate onSubmit={submit}>
      {wished.length > 0 ? (
        <div className="stack gap-2">
          <span className="field-label" id="client-wished">
            {t("client.wished")}
          </span>
          <ToggleButtonGroup aria-labelledby="client-wished" className="chips" selectionMode="single" selectedKeys={wished.includes(day) ? [day] : []} onSelectionChange={(keys) => setDay(wished.find((candidate) => keys.has(candidate)) ?? day)}>
            {wished.map((candidate) => (
              <ToggleButton key={candidate} id={candidate} className="chip">
                {formatWeekday(candidate)}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        </div>
      ) : null}
      <Field label={t("client.day")} type="date" value={day} onChange={setDay} error={faults.day} />
      {slots.length > 1 ? (
        <div className="stack gap-2">
          <span className="field-label" id="client-slot">
            {t("client.slot")}
          </span>
          <ToggleButtonGroup aria-labelledby="client-slot" className="chips" selectionMode="single" disallowEmptySelection selectedKeys={[slot]} onSelectionChange={(keys) => setSlot(slots.find((candidate) => keys.has(candidate)) ?? slot)}>
            {slots.map((candidate) => (
              <ToggleButton key={candidate} id={candidate} className="chip">
                {t(`client.slots.${candidate}`)}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        </div>
      ) : (
        <p className="soft m-0">{t("client.windowOnly")}</p>
      )}
      {slot === "time" ? (
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("client.from")} type="time" value={from} onChange={setFrom} error={faults.from} />
          <Field label={t("client.until")} type="time" value={until} onChange={setUntil} />
        </div>
      ) : null}
      <p className="soft m-0">{t("client.revision", { revision })}</p>
      {faults.other ? (
        <p className="field-error m-0" role="alert">
          {faults.other}
        </p>
      ) : null}
      <Button type="submit" variant="primary" isPending={send.isPending}>
        {t("client.confirm")}
      </Button>
    </form>
  );
}
