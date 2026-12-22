import { useMutation, useQuery, useQueryClient, useSuspenseQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState, type FormEvent } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { call, type Schemas } from "../../api/lite";
import { ApiProblem } from "../../api/problem";
import { useT, type T } from "../../i18n";
import { formatDate, formatWeekday } from "../../i18n/format";
import { Button } from "../../ui/Button";
import { Field } from "../../ui/Field";
import { Select } from "../../ui/Select";
import { Sheet } from "../../ui/Sheet";
import { problemText } from "../../ui/states";
import { firmApi, firmHomeQuery, firmPeopleQuery } from "../queries";

type FirmJob = Schemas["FirmJob"];
type Props = {
  isOpen: boolean;
  /** The jobs to assign. */
  targets: readonly FirmJob[];
  /** Set when the whole street is meant: the service then takes every job of it that can still be planned. */
  street: { postcode: string; street: string } | null;
  onClose: () => void;
  onDone: (sentence: string) => void;
};

const berlinDay = new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/Berlin", year: "numeric", month: "2-digit", day: "2-digit" });

/** The working day after `now`, as a calendar day in Europe/Berlin. */
export function nextWorkingDay(now: string): string {
  const day = new Date(`${berlinDay.format(new Date(now))}T00:00:00Z`);
  do day.setUTCDate(day.getUTCDate() + 1);
  while (day.getUTCDay() === 0 || day.getUTCDay() === 6);
  return day.toISOString().slice(0, 10);
}

/** The day all `targets` are agreed for, if they share one. */
function sharedAgreedDay(targets: readonly FirmJob[]): string | null {
  const days = new Set(targets.map((job) => job.agreed?.on ?? ""));
  const [only] = [...days];
  return days.size === 1 && only ? only : null;
}

/** How precisely the day was agreed: the whole day, a half, or a window. */
type Slot = "day" | "morning" | "afternoon" | "time";
const SLOTS: readonly Slot[] = ["day", "morning", "afternoon", "time"];

/** On what the appointment rests: nothing yet, an agreement with the household, or a written announcement. */
type Basis = "open" | "agreed" | "announced";

/** The strictest policy of `targets`: a job type without appointment wins, then one that needs a window. */
export function sharedPolicy(targets: readonly Pick<FirmJob, "policy">[]) {
  const policies = targets.map((job) => job.policy);
  const none = policies.some((policy) => policy.policy === "none");
  // The Auftraggeber agrees a client-owned day itself: the firm only staffs it.
  const client = policies.some((policy) => policy.policy === "client");
  const window = policies.some((policy) => policy.window);
  const notice = policies.length > 0 && policies.every((policy) => policy.policy === "notice");
  const earliest = policies.map((policy) => policy.earliest_announced ?? "").sort().at(-1) || null;
  const bases: Basis[] = none || client ? [] : notice ? ["open", "agreed", "announced"] : ["open", "agreed"];
  return { bases, slots: window ? (["time"] as const) : SLOTS, earliest, client };
}

/** The agreement to send, or `null` for a window without both times or with the end not after the start; `HH:MM` compares as text. */
export function agreedInput(slot: Slot, from: string, until: string): Schemas["AgreedInput"] | null {
  if (slot === "day") return {};
  if (slot === "time") return from && until && from < until ? { from, until } : null;
  return { half_day: slot };
}

type SlotState = { slot: Slot; from: string; until: string };

/** „Wann am Tag?": a whole day, a half, or a window from–until. */
function SlotPicker({ id, label, slots, value, onChange, error }: { id: string; label: string; slots: readonly Slot[]; value: SlotState; onChange: (next: SlotState) => void; error?: string | undefined }) {
  const t = useT();
  return (
    <div className="stack gap-2">
      {slots.length > 1 ? (
        <>
          <span className="field-label" id={id}>
            {label}
          </span>
          <ToggleButtonGroup
            aria-labelledby={id}
            className="chips"
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[value.slot]}
            onSelectionChange={(keys) => onChange({ ...value, slot: slots.find((candidate) => keys.has(candidate)) ?? "day" })}
          >
            {slots.map((candidate) => (
              <ToggleButton key={candidate} id={candidate} className="chip">
                {t(`firm.assign.slots.${candidate}`)}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        </>
      ) : null}
      {value.slot === "time" ? (
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("firm.assign.windowFrom")} type="time" value={value.from} onChange={(from) => onChange({ ...value, from })} error={error} />
          <Field label={t("firm.assign.windowUntil")} type="time" value={value.until} onChange={(until) => onChange({ ...value, until })} />
        </div>
      ) : null}
    </div>
  );
}

/** Every sentence of a refused assignment, each once. Nothing was assigned. */
function refusal(t: T, error: unknown, name: string, type: string, day: string): string[] {
  if (!(error instanceof ApiProblem)) return [problemText(t, error)];
  if (error.code === "not-eligible") {
    const reasons = error.faults.length > 0 ? error.faults.map((fault) => fault.sentence) : [error.detail ?? ""];
    return [...reasons.map((sentence) => t("firm.assign.notEligible", { name, type, day: formatDate(day), sentence })), ...(error.from ? [t("firm.assign.from", { date: formatDate(error.from) })] : [])];
  }
  const sentences = error.faults.map((fault) => fault.sentence);
  return sentences.length > 0 ? [...new Set(sentences)] : [problemText(t, error)];
}

/** „Wer?" and „Wann?": the office gives jobs to one of its people for a day. The service decides whether that person may. */
export function AssignSheet({ isOpen, targets, street, onClose, onDone }: Props) {
  const t = useT();
  const count = targets.length;
  return (
    <Sheet title={t("firm.assign.title", { count })} isOpen={isOpen} onOpenChange={(open) => !open && onClose()}>
      {isOpen ? <AssignForm targets={targets} street={street} onClose={onClose} onDone={onDone} /> : null}
    </Sheet>
  );
}

function AssignForm({ targets, street, onClose, onDone }: Omit<Props, "isOpen">) {
  const t = useT();
  const queryClient = useQueryClient();
  const { data: home } = useSuspenseQuery(firmHomeQuery);
  const people = useQuery(firmPeopleQuery);
  const [person, setPerson] = useState("");
  const [day, setDay] = useState(() => sharedAgreedDay(targets) ?? nextWorkingDay(home.clock.now));
  const policy = sharedPolicy(targets);
  const [basis, setBasis] = useState<Basis>("open");
  const [slot, setSlot] = useState<SlotState>({ slot: policy.slots[0] ?? "day", from: "", until: "" });
  const [alternative, setAlternative] = useState<SlotState & { day: string; places: string }>({ slot: policy.slots[0] ?? "day", from: "", until: "", day: "", places: "1" });
  const [tried, setTried] = useState(false);
  const chosen = agreedInput(slot.slot, slot.from, slot.until);
  const otherChosen = agreedInput(alternative.slot, alternative.from, alternative.until);
  const places = Number(alternative.places);
  const placesOk = Number.isInteger(places) && places >= 1;
  const windowOk = basis === "open" || chosen !== null;
  const alternativeOk = basis !== "announced" || (Boolean(alternative.day) && otherChosen !== null && placesOk);
  const linked = (people.data?.items ?? []).filter((candidate) => candidate.link.state === "active");
  const name = linked.find((candidate) => candidate.person === person)?.name ?? "";
  const type = targets[0]?.job_type_name ?? "";

  const assign = useMutation({
    mutationFn: () =>
      call(
        firmApi.POST("/api/v1/firm/assignments", {
          body: {
            person,
            day,
            jobs: street ? null : targets.map((job) => job.id),
            street,
            agreed: basis === "agreed" ? chosen : null,
            announced: basis === "announced" && chosen && otherChosen ? { ...chosen, alternative: { ...otherChosen, day: alternative.day, places } } : null,
          },
        }),
      ),
    onSuccess: async (done) => {
      await queryClient.invalidateQueries({ queryKey: ["firm"] });
      const doneKey = basis === "agreed" ? "firm.assign.doneAgreed" : basis === "announced" ? "firm.assign.doneAnnounced" : "firm.assign.done";
      onDone(t(doneKey, { count: done.assigned, name: done.name, day: formatWeekday(done.day) }));
    },
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    setTried(true);
    if (!person || !day || !windowOk || !alternativeOk) return;
    assign.mutate();
  }

  if (targets.length === 0) {
    return (
      <>
        <p>{t("firm.assign.nothing")}</p>
        <div className="sheet-actions">
          <Button large onPress={onClose}>
            {t("app.back")}
          </Button>
        </div>
      </>
    );
  }
  if (people.data && linked.length === 0) {
    return (
      <>
        <p>{t("firm.assign.nobody")}</p>
        <div className="sheet-actions">
          <Link to="/f/monteure" className="btn primary large">
            {t("firm.assign.toPeople")}
          </Link>
          <Button variant="quiet" large onPress={onClose}>
            {t("app.back")}
          </Button>
        </div>
      </>
    );
  }

  return (
    <form onSubmit={submit} noValidate className="grid gap-4">
      <div className="field">
        <span className="field-label" aria-hidden="true">
          {t("firm.assign.who")}
        </span>
        <Select
          label={t("firm.assign.who")}
          value={person}
          unset={!person}
          onChange={(next) => {
            setPerson(next);
            assign.reset();
          }}
          options={[
            ...(person ? [] : [{ id: "", label: t("firm.assign.choose") }]),
            ...linked.map((candidate) => ({
              id: candidate.person,
              label: `${candidate.name} · ${t(candidate.eligibility.every((answer) => answer.eligible) ? "firm.assign.may" : "firm.assign.mayNot")}`,
            })),
          ]}
        />
        {tried && !person ? <span className="field-error">{t("firm.assign.whoMissing")}</span> : null}
      </div>
      <Field
        label={t("firm.assign.when")}
        type="date"
        value={day}
        onChange={(next) => {
          setDay(next);
          assign.reset();
        }}
        error={tried && !day ? t("firm.assign.whenMissing") : undefined}
      />
      {policy.bases.length === 0 ? (
        <p className="field-hint m-0">{t(policy.client ? "firm.assign.byClient" : "firm.assign.noAppointment")}</p>
      ) : (
        <div className="stack gap-2">
          <span className="field-label" id="assign-basis">
            {t("firm.assign.basis")}
          </span>
          <ToggleButtonGroup
            aria-labelledby="assign-basis"
            className="chips"
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[basis]}
            onSelectionChange={(keys) => {
              const next = policy.bases.find((candidate) => keys.has(candidate)) ?? "open";
              setBasis(next);
              if (next === "announced" && policy.earliest && day < policy.earliest) setDay(policy.earliest);
              assign.reset();
            }}
          >
            {policy.bases.map((candidate) => (
              <ToggleButton key={candidate} id={candidate} className="chip">
                {t(`firm.assign.bases.${candidate}`)}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        </div>
      )}
      {basis !== "open" ? (
        <SlotPicker
          id="assign-slot"
          label={t("firm.assign.slot")}
          slots={policy.slots}
          value={slot}
          onChange={(next) => {
            setSlot(next);
            assign.reset();
          }}
          error={tried && !windowOk ? t("firm.assign.windowWrong") : undefined}
        />
      ) : null}
      {basis === "agreed" ? <p className="field-hint m-0">{t("firm.assign.agreedHint")}</p> : null}
      {basis === "announced" ? (
        <fieldset className="stack gap-3 m-0 p-0 border-0">
          <legend className="field-label">{t("firm.assign.alternative")}</legend>
          <p className="field-hint m-0">{t("firm.assign.announcedHint", { date: policy.earliest ? formatDate(policy.earliest) : "" })}</p>
          <Field
            label={t("firm.assign.alternativeDay")}
            type="date"
            value={alternative.day}
            onChange={(next) => {
              setAlternative({ ...alternative, day: next });
              assign.reset();
            }}
            error={tried && !alternative.day ? t("firm.assign.alternativeDayMissing") : undefined}
          />
          <SlotPicker
            id="assign-alternative-slot"
            label={t("firm.assign.alternativeSlot")}
            slots={policy.slots}
            value={alternative}
            onChange={(next) => {
              setAlternative({ ...alternative, ...next });
              assign.reset();
            }}
            error={tried && otherChosen === null ? t("firm.assign.windowWrong") : undefined}
          />
          <Field
            label={t("firm.assign.places")}
            type="number"
            inputMode="numeric"
            value={alternative.places}
            onChange={(next) => {
              setAlternative({ ...alternative, places: next });
              assign.reset();
            }}
            hint={t("firm.assign.placesHint")}
            error={tried && !placesOk ? t("firm.assign.placesWrong") : undefined}
          />
        </fieldset>
      ) : null}
      {assign.error ? (
        <div className="notice critical" role="alert">
          <div>
            {refusal(t, assign.error, name, type, day).map((sentence) => (
              <p key={sentence}>{sentence}</p>
            ))}
          </div>
        </div>
      ) : null}
      <div className="sheet-actions">
        <Button type="submit" variant="primary" large isPending={assign.isPending}>
          {t("firm.assign.submit")}
        </Button>
        <Button variant="quiet" large onPress={onClose}>
          {t("app.back")}
        </Button>
      </div>
      <p className="faint text-center">{t("firm.assign.private")}</p>
    </form>
  );
}
