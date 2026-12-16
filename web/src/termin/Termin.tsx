import { useEffect, useId, useState } from "react";
import { call, open as api, type Schemas } from "../api/lite";
import { ApiProblem, problemSentence } from "../api/problem";
import { setLanguage, useLanguage, type Language } from "../i18n/core";
import { Button } from "../lite/Button";
import { Radios } from "../lite/Radio";
import { announce, focusOn } from "../ui/announce";
import { Brand } from "../ui/shapes";
import { calendar, uidOf } from "./ics";
import { useT, type Anrede, type T } from "./i18n";

type Household = Schemas["Household"];
type Half = "morning" | "afternoon";
const MOST = 3;

const at = (day: string) => new Date(Date.parse(`${day}T00:00:00Z`));
const locale = (language: Language) => (language === "en" ? "en-GB" : "de-DE");

/** „Dienstag, 15. Dezember 2026“ */
export const longDay = (day: string, language: Language) =>
  new Intl.DateTimeFormat(locale(language), { weekday: "long", day: "numeric", month: "long", year: "numeric", timeZone: "UTC" }).format(at(day));

/** „Di 15.12.“ */
export const shortDay = (day: string, language: Language) => {
  const weekday = new Intl.DateTimeFormat(locale(language), { weekday: "short", timeZone: "UTC" }).format(at(day)).replace(".", "");
  return `${weekday} ${day.slice(8, 10)}.${day.slice(5, 7)}.`;
};

/** „15.12.2026“, as German dates are written in every language here. */
const plainDay = (day: string) => `${day.slice(8, 10)}.${day.slice(5, 7)}.${day.slice(0, 4)}`;

/** The agreed part of the day in words, exactly as agreed. */
export function slotOf(t: T, agreed: Pick<NonNullable<Household["agreed"]>, "from" | "until" | "half_day">): string {
  if (agreed.from && agreed.until) return t("termin.window", { from: agreed.from, until: agreed.until });
  if (agreed.half_day) return t(`termin.${agreed.half_day}`);
  return t("termin.whole");
}

/** The household's appointment: the day, the firm, the calendar, a wish for another day and whom to ask. */
export function Termin({ linkKey, household, onChange }: { linkKey: string; household: Household; onChange: (next: Household) => void }) {
  const anrede = household.anrede as Anrede;
  const t = useT(anrede);
  const language = useLanguage();
  const { agreed, state } = household;
  const work = household.job_type_name;
  const open = state === "open";

  useEffect(() => {
    document.title = `${t("termin.document")} · ${household.auftraggeber.name}`;
  }, [t, household.auftraggeber.name]);

  const headline = !open ? t(`termin.${state}`, { name: household.auftraggeber.name }) : agreed ? longDay(agreed.on, language) : t("termin.noneLead", { work });

  return (
    <div className="termin-body">
      <p className="from-name">
        <Brand />
        {t("termin.from", { name: household.auftraggeber.name })}
      </p>
      {open && agreed ? <p className="kicker">{t("termin.agreedLead", { work })}</p> : null}
      <h1 id="termin-day" tabIndex={-1}>
        {headline}
      </h1>
      {open && agreed ? (
        <>
          <p className="slot">{slotOf(t, agreed)}</p>
          {agreed.basis === "notice" ? <p>{t("termin.announced")}</p> : null}
          {agreed.basis === "client" ? <p>{t("termin.byClient", { name: household.auftraggeber.name })}</p> : null}
          {household.alternative?.state === "taken" ? <p>{t("termin.altTaken")}</p> : null}
          {household.firm_name ? <p>{t("termin.firm", { firm: household.firm_name })}</p> : null}
          <p>{t("termin.home")}</p>
          <CalendarButton t={t} linkKey={linkKey} household={household} agreed={agreed} />
        </>
      ) : open ? (
        <>
          <p>
            {household.client_owned
              ? t("termin.noneClient", { name: household.auftraggeber.name })
              : household.firm_name
                ? t("termin.noneFirm", { firm: household.firm_name })
                : t("termin.noneNoFirm")}
          </p>
          <p className="period">
            {household.period.first
              ? t("termin.period", { first: plainDay(household.period.first), last: plainDay(household.period.last) })
              : t("termin.periodUntil", { last: plainDay(household.period.last) })}
          </p>
        </>
      ) : null}
      {open && household.alternative && household.alternative.state !== "taken" ? (
        <Alternative t={t} linkKey={linkKey} alternative={household.alternative} onChange={onChange} />
      ) : null}
      {open ? <Wish t={t} linkKey={linkKey} household={household} onChange={onChange} /> : null}
      <Contact t={t} household={household} />
      <footer className="termin-foot">
        <p>{t("termin.privacy")}</p>
        <button type="button" className="link-button" lang={language === "en" ? "de" : "en"} onClick={() => void setLanguage(language === "en" ? "de" : "en")}>
          {t("termin.language")}
        </button>
      </footer>
    </div>
  );
}

function CalendarButton({ t, linkKey, household, agreed }: { t: T; linkKey: string; household: Household; agreed: NonNullable<Household["agreed"]> }) {
  const download = async () => {
    const firm = household.firm_name ? ` · ${household.firm_name}` : "";
    const slot = agreed.from ? "" : ` (${slotOf(t, agreed)})`;
    const contact = household.auftraggeber.phone ?? household.auftraggeber.email;
    const file = calendar({
      uid: await uidOf(linkKey),
      stamp: new Date(),
      agreed,
      summary: `${household.job_type_name}${firm}${slot}`,
      // The key stays out: a calendar is synced to places the link should not go.
      description: `${t("termin.question")} ${household.auftraggeber.name}: ${contact}`,
    });
    const url = URL.createObjectURL(new Blob([file], { type: "text/calendar;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `termin-${agreed.on}.ics`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  return (
    <Button variant="primary" large className="calendar" onClick={() => void download()}>
      {t("termin.calendar")}
    </Button>
  );
}

/** The Ersatztermin of a written announcement: one action takes it, while a place is free and until the day before. */
function Alternative({ t, linkKey, alternative, onChange }: { t: T; linkKey: string; alternative: NonNullable<Household["alternative"]>; onChange: (next: Household) => void }) {
  const language = useLanguage();
  const heading = useId();
  const [pending, setPending] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const day = longDay(alternative.on, language);
  const gone = alternative.state === "gone" || refused !== null;

  const take = async () => {
    setPending(true);
    setFailure(null);
    try {
      const next = await call(api.POST("/api/v1/household/{key}/alternative", { params: { path: { key: linkKey } }, body: {} }));
      onChange(next);
      announce(t("termin.altMoved", { date: day }));
      focusOn("termin-day");
    } catch (error) {
      // A refusal says the place is gone or the time is over, in a sentence neutral to either Anrede.
      if (error instanceof ApiProblem && error.status === 409) {
        setRefused(error.detail ?? t("termin.altGone", { date: day }));
        focusOn("alternative-state");
      } else {
        setFailure(problemSentence(error, { offline: t("termin.offline"), unknown: t("termin.failure") }));
      }
    } finally {
      setPending(false);
    }
  };

  return (
    <section className="alternative" aria-labelledby={heading}>
      <h2 id={heading}>{t("termin.altTitle")}</h2>
      <div id="alternative-state" tabIndex={-1}>
        {gone ? (
          <p role={refused ? "alert" : undefined}>{refused ?? t("termin.altGone", { date: day })}</p>
        ) : (
          <>
            <p>{t("termin.altLead")}</p>
            <p className="slot">{`${day}, ${slotOf(t, alternative)}`}</p>
            {alternative.take_until ? <p className="hint">{t("termin.altUntil", { date: plainDay(alternative.take_until) })}</p> : null}
          </>
        )}
      </div>
      {failure ? (
        <p className="field-error" role="alert">
          {failure}
        </p>
      ) : null}
      {gone ? null : (
        <Button variant="primary" large pending={pending} onClick={() => void take()}>
          {t("termin.altTake")}
        </Button>
      )}
    </section>
  );
}

function Wish({ t, linkKey, household, onChange }: { t: T; linkKey: string; household: Household; onChange: (next: Household) => void }) {
  const language = useLanguage();
  const heading = useId();
  const [days, setDays] = useState<string[]>(household.request?.days.filter((day) => household.choosable.includes(day)) ?? []);
  const [half, setHalf] = useState<Half | "any">(household.request?.half_day ?? "any");
  const [pending, setPending] = useState(false);
  const [errors, setErrors] = useState<{ days?: string | undefined; half?: string | undefined; general?: string | undefined }>({});
  const full = days.length >= MOST;
  const request = household.request;

  const toggle = (day: string, on: boolean) => {
    setErrors({});
    setDays((before) => (on ? [...before, day].sort() : before.filter((other) => other !== day)));
  };

  const send = async () => {
    if (days.length === 0) {
      setErrors({ days: t("termin.pickDays") });
      focusOn("wish-days");
      return;
    }
    setPending(true);
    try {
      const next = await call(
        api.POST("/api/v1/household/{key}/day-request", {
          params: { path: { key: linkKey } },
          body: { days, ...(half === "any" ? {} : { half_day: half }) },
        }),
      );
      onChange(next);
      setErrors({});
      announce(household.client_owned ? t("termin.sentClient", { name: household.auftraggeber.name }) : t("termin.sent"));
      focusOn("wish-sent");
    } catch (error) {
      const faults = error instanceof ApiProblem ? error.faults : [];
      const at = (prefix: string) => faults.find((fault) => fault.field === prefix || fault.field.startsWith(`${prefix}/`))?.sentence;
      const found = { days: at("/days"), half: at("/half_day") };
      setErrors(found.days || found.half ? found : { general: problemSentence(error, { offline: t("termin.offline"), unknown: t("termin.failure") }) });
    } finally {
      setPending(false);
    }
  };

  const halves = [
    { value: "any" as const, label: t("termin.halfAny") },
    { value: "morning" as const, label: t("termin.morning") },
    { value: "afternoon" as const, label: t("termin.afternoon") },
  ];

  return (
    <section className="wish" aria-labelledby={heading}>
      <h2 id={heading}>{t(household.agreed ? "termin.wishTitle" : "termin.wishTitleNone")}</h2>
      {request ? (
        <div id="wish-sent" className="wish-made" tabIndex={-1}>
          <p>
            {t("termin.wish", {
              date: plainDay(request.created_at.slice(0, 10)),
              days: [...request.days.map((day) => shortDay(day, language)), ...(request.half_day ? [t(`termin.${request.half_day}`)] : [])].join(", "),
            })}
          </p>
          <p className="hint">{t("termin.wishAgain")}</p>
        </div>
      ) : null}
      {household.requestable ? (
        <form
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            void send();
          }}
        >
          <p>
            {household.client_owned ? t("termin.wishLeadClient", { name: household.auftraggeber.name }) : t("termin.wishLead")} {household.agreed ? t("termin.wishStands") : null}
          </p>
          <fieldset id="wish-days" className="days" tabIndex={-1} aria-describedby="wish-days-hint" aria-invalid={errors.days ? true : undefined}>
            <legend>{t("termin.days")}</legend>
            <p id="wish-days-hint" className="hint" aria-live="polite">
              {full ? t("termin.daysFull") : t("termin.daysHint")}
            </p>
            <div className="day-grid">
              {household.choosable.map((day) => {
                const checked = days.includes(day);
                return (
                  <label key={day} className="day">
                    <input type="checkbox" value={day} checked={checked} disabled={!checked && full} onChange={(event) => toggle(day, event.target.checked)} />
                    <span>{shortDay(day, language)}</span>
                  </label>
                );
              })}
            </div>
            {errors.days ? <span className="field-error">{errors.days}</span> : null}
          </fieldset>
          <Radios legend={t("termin.half")} options={halves} value={half} onChange={setHalf} error={errors.half} />
          {errors.general ? (
            <p className="field-error" role="alert">
              {errors.general}
            </p>
          ) : null}
          <Button type="submit" variant={household.agreed ? "default" : "primary"} large pending={pending}>
            {t("termin.send")}
          </Button>
        </form>
      ) : (
        <p>{t(household.choosable.length === 0 ? "termin.noDays" : "termin.underWay")}</p>
      )}
    </section>
  );
}

function Contact({ t, household }: { t: T; household: Household }) {
  const { name, phone, email } = household.auftraggeber;
  return (
    <section className="contact" aria-labelledby="termin-contact">
      <h2 id="termin-contact">{t("termin.question")}</h2>
      {phone ? (
        <p>
          {t("termin.call", { name })} <a href={`tel:${phone.replace(/[^\d+]/g, "")}`}>{phone}</a>
        </p>
      ) : (
        <p>
          {t("termin.write", { name })} <a href={`mailto:${email}`}>{email}</a>
        </p>
      )}
    </section>
  );
}
