// The mock's acceptance, statements and Akte: notices at submission, acceptance by
// lapse or by a person, objections and rework, the week's statements sealed by the
// clock's pass, the firm's line objections, and the Akte with its bundle. Amounts
// are integer cents throughout. A job whose reference ends in a number that leaves
// 18 when divided by 20 (PM-4718, PM-4738) is the sample.
import type * as C from "../api/contract";
import type { Schemas } from "../api/lite";
import { formatCents, formatDate } from "../i18n/format";
import { AUFTRAGGEBER, FIRM, NO_TARGET, record, Refusal, scenario, world, type Job } from "./db";
import * as visit from "./visit";

const DAY = 86_400_000;
const PRICE = { done: 3850, "wasted-trip": 1200 } as const;
const ITEM_LABEL = { done: "Erledigt", "wasted-trip": "Fehlfahrt" } as const;
const TERMS = { acceptance: 10, review: 4, payment: 14, paid: ["customer", "client"] };
const JOB_TYPE_LABEL = "Zählerwechsel Strom";
const FRAMEWORK_VERSION = "sha256:5d1c0e7a9b3f42c8d6e1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a2b1c0d9";
const KID = "3f2a9c11";
const FINGERPRINT = "3f2a9c11b7e04d55a1c8e2f6d9b04a73";
const MAX_NOTE = 500;
const MAX_LINE_OBJECTIONS = 20;

/** The public holidays of Nordrhein-Westfalen the sample runs through. */
const HOLIDAYS = new Set([
  "2026-01-01", "2026-04-03", "2026-04-06", "2026-05-01", "2026-05-14", "2026-05-25", "2026-06-04", "2026-10-03", "2026-11-01", "2026-12-25", "2026-12-26",
  "2027-01-01", "2027-03-26", "2027-03-29", "2027-05-01", "2027-05-06", "2027-05-17", "2027-05-27", "2027-10-03", "2027-11-01", "2027-12-25", "2027-12-26",
]);

export const DEFECT_LABEL: Record<C.Defect, string> = {
  "serial-mismatch": "Zählernummer stimmt nicht",
  "reading-implausible": "Zählerstand nicht plausibel",
  "photo-unusable": "Foto nicht verwertbar",
  "seals-damaged": "Eichmarken oder Plomben beschädigt",
  "installation-faulty": "Einbau fehlerhaft",
  other: "Anderer Mangel",
};
const HOW_LABEL = { lapsed: "Frist abgelaufen", person: "von einer Person", system: "vom System des Auftraggebers" } as const;
const REASON_LABEL: Record<C.LineObjectionReason, string> = {
  "price-wrong": "Preis stimmt nicht",
  "party-wrong": "Verantwortung falsch zugeordnet",
  "missing-line": "Es fehlt ein Auftrag",
  other: "Anderes",
};
const STATE_LABEL: Record<C.StatementState, string> = { open: "vorläufig", review: "vorläufig, in Prüfung", sealed: "abgeschlossen", paid: "bezahlt" };
const LINE_LABEL: Record<C.LineState, string> = { expected: "erwartet", owed: "abgenommen", sealed: "abgerechnet", paid: "bezahlt", "not-paid": "nicht vergütet", refused: "Preis fehlt" };

type NoticeRow = C.Notice & { job_id: string };
type AcceptanceRow = Omit<C.Acceptance, "how" | "reserved"> & { notice_id: string; how: keyof typeof HOW_LABEL; reserved: string[] };
type ObjectionRow = Omit<C.Objection, "defects"> & { job_id: string; defects: string[] };
type SealedRow = { id: string; firm: string; firm_name: string; week: C.Week; sealed_at: string; due_on: string; digest: string; lines: C.StatementLine[]; paid_on: string | null };
type LineObjectionRow = Omit<C.LineObjection, "reason"> & { firm: string; reason: C.LineObjectionReason };
type ResultRow = { job_id: string; visit_id: string; digest: string; created_at: string; document: Record<string, unknown> };

export type State = {
  notices: NoticeRow[];
  acceptances: Record<string, AcceptanceRow>;
  objections: ObjectionRow[];
  /** Failed visits a job had before its latest return: a rework round counts afresh. */
  rounds: Record<string, number>;
  visitResults: ResultRow[];
  sealed: SealedRow[];
  lineObjections: LineObjectionRow[];
  /** Firms other than the sample's, for the synthetic world. */
  firms: Record<string, string>;
};
export const fresh = (): State => ({ notices: [], acceptances: {}, objections: [], rounds: {}, visitResults: [], sealed: [], lineObjections: [], firms: {} });

const db = () => world.db;

// ── Days, weeks and working days ─────────────────────────────────────────────

const berlin = new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" });
export const berlinDay = (ms: number) => berlin.format(new Date(ms));
export const today = () => berlinDay(db().now);
const utc = (day: string) => Date.parse(`${day}T00:00:00Z`);
export const addDays = (day: string, days: number) => new Date(utc(day) + days * DAY).toISOString().slice(0, 10);
export const isWorkday = (day: string) => {
  const weekday = new Date(utc(day)).getUTCDay();
  return weekday !== 0 && weekday !== 6 && !HOLIDAYS.has(day);
};
export function addWorkdays(day: string, count: number): string {
  let at = day;
  for (let left = count; left > 0; ) {
    at = addDays(at, 1);
    if (isWorkday(at)) left -= 1;
  }
  return at;
}
/** Working days from `from` up to and including `until`, `from` itself counted when it is one. */
function workdaysLeft(from: string, until: string): number {
  let count = 0;
  for (let at = from; at <= until; at = addDays(at, 1)) if (isWorkday(at)) count += 1;
  return count;
}
/** The instant a Berlin day begins. */
export function dayStart(day: string): number {
  for (const hours of [1, 2]) {
    const at = utc(day) - hours * 3_600_000;
    if (berlinDay(at) === day && berlinDay(at - 1) !== day) return at;
  }
  return utc(day) - 3_600_000;
}

export function weekOf(day: string): C.Week {
  const monday = addDays(day, -((new Date(utc(day)).getUTCDay() + 6) % 7));
  const thursday = new Date(utc(addDays(monday, 3)));
  const year = thursday.getUTCFullYear();
  const number = Math.floor((thursday.getTime() - Date.UTC(year, 0, 1)) / DAY / 7) + 1;
  return { id: `${year}-w${String(number).padStart(2, "0")}`, label: `KW ${number}/${year}`, from: monday, to: addDays(monday, 6) };
}
const sealOn = (week: C.Week) => addDays(addWorkdays(week.to, TERMS.review), 1);
const dueOn = (sealDay: string) => addDays(sealDay, TERMS.payment);
const statementId = (firm: string, week: C.Week) => `${firm}-${week.id}`;
const weekShort = (week: C.Week) => week.label.replace(/\/\d+$/, "");

/** A digest of the form of a SHA-256, the same for the same text. */
function digestOf(text: string): string {
  let hex = "";
  for (let seed = 0; seed < 8; seed += 1) {
    let hash = (0x811c9dc5 ^ seed) >>> 0;
    for (let index = 0; index < text.length; index += 1) hash = Math.imul(hash ^ text.charCodeAt(index), 0x01000193) >>> 0;
    hex += hash.toString(16).padStart(8, "0");
  }
  return `sha256:${hex}`;
}

const development = () => scenario() !== "production";
const firmName = (firm: string) => (firm === FIRM.id ? FIRM.name : (db().firms[firm] ?? firm));
const jobs = () => db().jobs;
const jobOf = (jobId: string) => world.jobOf(jobId);

// ── Notices, marks and acceptance ────────────────────────────────────────────

const noticesOf = (jobId: string) => db().notices.filter((notice) => notice.job_id === jobId);
const latestNotice = (jobId: string) => noticesOf(jobId).at(-1);
const objectionOn = (noticeId: string) => db().objections.find((objection) => objection.notice_id === noticeId);
const publicNotice = ({ job_id: _job, ...notice }: NoticeRow): C.Notice => notice;
const coded = (codes: readonly string[]): C.Coded[] => codes.map((code) => ({ code, label: DEFECT_LABEL[code as C.Defect] ?? code }));
const labels = (codes: readonly string[]) => coded(codes).map((defect) => defect.label).join(", ");

export const isSample = (job: Pick<Job, "reference">) => Number(job.reference.replace(/\D/g, "")) % 20 === 18;

/** The sentence every notice carries. */
const noticeSentence = (firm: string, reference: string, acceptBy: string) =>
  `${firm} meldet den Auftrag ${reference} als fertiggestellt und bittet um Abnahme bis zum ${formatDate(acceptBy)}. Wird die Abnahme bis dahin nicht unter Angabe mindestens eines Mangels verweigert, gilt die Leistung als abgenommen (§ 640 Abs. 2 BGB).`;
const lapseSentence = (acceptBy: string) => `Ohne Einwand gilt der Auftrag am ${formatDate(acceptBy)} als abgenommen.`;

/** At a submission: the notice with its date, the sample, and the result kept beside the earlier ones. */
export function onSubmitted(job: Job, visitId: string, at: string) {
  const acceptBy = addWorkdays(berlinDay(Date.parse(at)), TERMS.acceptance);
  db().notices.push({ id: world.id("ntc"), job_id: job.id, visit_id: visitId, submitted_at: at, accept_by: acceptBy, firm: job.firm ?? FIRM.id, firm_name: job.firm_name ?? FIRM.name, sentence: noticeSentence(job.firm_name ?? FIRM.name, job.reference, acceptBy) });
  if (isSample(job)) {
    db().flags.push({ id: world.id("flag"), kind: "sample", job_id: job.id, firm: null, reason: "", sentence: `Stichprobe: Bitte ansehen. ${lapseSentence(acceptBy)}`, created_at: at, seen_at: null });
  }
}

/** Every result a job's visits stored, oldest first. */
export function onResult(job: Job, visitId: string, digest: string, at: string, document: Record<string, unknown>) {
  db().visitResults.push({ job_id: job.id, visit_id: visitId, digest, created_at: at, document });
}

/** How many failed visits a job may still have in its current round. */
export const roundFailed = (job: Job) => job.failed_visits - (db().rounds[job.id] ?? 0);

const marksOf = (jobId: string): C.Mark[] =>
  db()
    .flags.filter((flag) => flag.job_id === jobId && (flag.kind === "photo-kept" || flag.kind === "sample"))
    .map((flag) =>
      flag.kind === "sample"
        ? { kind: "sample", label: "Stichprobe", detail: null, seen: Boolean(flag.seen_at) }
        : { kind: "photo-kept", label: "Foto mit Begründung behalten", detail: flag.reason, seen: Boolean(flag.seen_at) },
    );
const marked = (jobId: string, state: Job["state"]) => state === "submitted" && marksOf(jobId).length > 0;

const acceptanceOf = (jobId: string): C.Acceptance | null => {
  const row = db().acceptances[jobId];
  if (!row) return null;
  return { accepted_on: row.accepted_on, how: { code: row.how, label: HOW_LABEL[row.how] }, reserved: coded(row.reserved), by: row.by, recorded_at: row.recorded_at };
};
const objectionsOf = (jobId: string): C.Objection[] =>
  db()
    .objections.filter((objection) => objection.job_id === jobId)
    .map(({ job_id: _job, defects, ...objection }) => ({ ...objection, defects: coded(defects) }));

/** The open band of a job returned for rework, while it is back with the firm. */
export function reworkOf(job: Job): C.Rework | null {
  const returns = returnsOf(job.id);
  const last = db().objections.filter((objection) => objection.job_id === job.id).at(-1);
  if (job.state !== "placed" || returns === 0 || !last) return null;
  return { returns, returned_at: last.created_at, defects: coded(last.defects), note: last.note };
}
const returnsOf = (jobId: string) => db().objections.filter((objection) => objection.job_id === jobId).length;

function accept(job: Job, how: AcceptanceRow["how"], by: AcceptanceRow["by"], acceptedOn: string, reserved: string[]) {
  const notice = latestNotice(job.id);
  if (!notice) return;
  db().acceptances[job.id] = { notice_id: notice.id, accepted_on: acceptedOn, how, reserved, by, recorded_at: world.iso(db().now) };
  record(job, "accepted", "accepted", "Abgenommen", reserved.length ? `Vorbehalten: ${labels(reserved)}` : null, how === "lapsed" ? "pass" : by);
  for (const flag of db().flags) if (flag.job_id === job.id && (flag.kind === "photo-kept" || flag.kind === "sample") && !flag.seen_at) flag.seen_at = world.iso(db().now);
  world.event("job.accepted", job.reference, { job_id: job.id, accepted_on: acceptedOn, how: { code: how, label: HOW_LABEL[how] }, reserved: coded(reserved), notice_id: notice.id, result: visit.resultRef(job.id) }, job);
}

/** Why a job cannot be accepted or returned now, or `null`. */
function notWaiting(job: Job): Refusal | null {
  const acceptance = db().acceptances[job.id];
  if ((job.state === "accepted" || job.state === "settled") && acceptance) {
    return new Refusal(409, "wrong-state", `Der Auftrag ist seit dem ${formatDate(acceptance.accepted_on)} abgenommen.`, undefined, { accepted_on: acceptance.accepted_on });
  }
  const notice = latestNotice(job.id);
  if (job.state !== "submitted" || !notice) return new Refusal(409, "wrong-state", "Der Auftrag wartet nicht auf eine Abnahme.");
  if (notice.accept_by < today()) return new Refusal(409, "wrong-state", `Der Auftrag ist seit dem ${formatDate(notice.accept_by)} abgenommen.`, undefined, { accepted_on: notice.accept_by });
  return null;
}

function defectFaults(defects: readonly string[], note: string | null, needOne: boolean): Schemas["Fault"][] {
  const faults: Schemas["Fault"][] = [];
  if (needOne && defects.length === 0) faults.push({ field: "/defects", code: "missing", sentence: "Bitte mindestens einen Mangel nennen." });
  defects.forEach((defect, index) => {
    if (!(defect in DEFECT_LABEL)) faults.push({ field: `/defects/${index}`, code: "not-a-defect", sentence: "Diesen Mangel gibt es nicht." });
    else if (defects.indexOf(defect) !== index) faults.push({ field: `/defects/${index}`, code: "duplicate", sentence: "Dieser Mangel ist schon genannt." });
  });
  if (needOne && defects.includes("other") && !note?.trim()) faults.push({ field: "/note", code: "missing", sentence: "Bitte den Mangel kurz beschreiben." });
  if (note && note.length > MAX_NOTE) faults.push({ field: "/note", code: "too-long", sentence: "Höchstens 500 Zeichen." });
  return faults;
}

const KNOWN_INPUT = new Set(["decision", "defects", "note"]);

/** `POST /jobs/{id}/acceptance`: accept, with reserved defects, or return with defects. */
export function decide(jobId: string, input: C.AcceptanceInput, by: "coordinator" | "system" = "coordinator") {
  const job = jobOf(jobId);
  const unknown = Object.keys(input).filter((key) => !KNOWN_INPUT.has(key));
  if (unknown.length > 0) throw new Refusal(422, "invalid-input", "Diese Angaben gibt es hier nicht.", unknown.map((key) => ({ field: `/${key}`, code: "unknown-field", sentence: "Dieses Feld gibt es hier nicht." })));
  const defects = Array.isArray(input.defects) ? input.defects : [];
  const note = typeof input.note === "string" ? input.note : null;
  if (input.decision !== "accept" && input.decision !== "object") throw new Refusal(422, "invalid-input", "Bitte abnehmen oder einen Mangel melden.", [{ field: "/decision", code: "not-a-decision", sentence: "Bitte abnehmen oder einen Mangel melden." }]);
  const faults = defectFaults(defects, note, input.decision === "object");
  if (input.decision === "accept" && note !== null) faults.push({ field: "/note", code: "not-allowed", sentence: "Beim Abnehmen gibt es keine Beschreibung." });
  if (faults.length > 0) throw new Refusal(422, "invalid-input", "So geht es nicht.", faults);
  const refusal = notWaiting(job);
  if (refusal) throw refusal;
  if (input.decision === "accept") accept(job, by === "system" ? "system" : "person", by, today(), defects);
  else returnJob(job, defects, note?.trim() || null, by);
  world.save();
  return jobView(jobId);
}

function returnJob(job: Job, defects: string[], note: string | null, by: "coordinator" | "system") {
  const notice = latestNotice(job.id);
  if (!notice) return;
  db().objections.push({ id: world.id("obj"), job_id: job.id, notice_id: notice.id, created_at: world.iso(db().now), defects, note, by });
  db().rounds[job.id] = job.failed_visits;
  delete db().assignments[job.id];
  for (const flag of db().flags) if (flag.job_id === job.id && (flag.kind === "photo-kept" || flag.kind === "sample") && !flag.seen_at) flag.seen_at = world.iso(db().now);
  const returns = returnsOf(job.id);
  record(job, "placed", "returned", `Zurückgegeben: ${labels(defects)}`);
  if (returns >= 2) {
    db().flags.push({ id: world.id("flag"), kind: "returned-again", job_id: job.id, firm: null, reason: labels(defects), sentence: `Zum ${returns}. Mal zurückgegeben: ${labels(defects)}.`, created_at: world.iso(db().now), seen_at: null });
  }
  world.event("job.returned", job.reference, { job_id: job.id, notice_id: notice.id, defects: coded(defects), returns, firm: job.firm }, job);
  db().mail.unshift({
    id: world.id("mail"),
    to: "buero@elektro-meier.example",
    subject: `Nacharbeit für ${AUFTRAGGEBER.name}: ${job.reference}`,
    created_at: world.iso(db().now),
    text: ["Hallo,", "", `der Auftrag ${job.reference} wurde nicht abgenommen.`, `Mängel: ${labels(defects)}.`, "", "In eurem Arbeitsbereich steht, was zu tun ist. Öffnet ihn mit eurem Link.", "", AUFTRAGGEBER.name, ""].join("\n"),
    html: "",
    links: [],
  });
}

const KNOWN_BULK = new Set(["jobs", "reserved"]);

/** `POST /acceptances`: all or nothing. */
export function acceptMany(input: { jobs: string[]; reserved: string[] }) {
  const unknown = Object.keys(input).filter((key) => !KNOWN_BULK.has(key));
  const faults: Schemas["Fault"][] = unknown.map((key) => ({ field: `/${key}`, code: "unknown-field", sentence: "Dieses Feld gibt es hier nicht." }));
  const ids = Array.isArray(input.jobs) ? input.jobs : [];
  if (ids.length > 500) throw new Refusal(413, "limit", "Höchstens 500 Aufträge auf einmal.");
  if (ids.length === 0) faults.push({ field: "/jobs", code: "missing", sentence: "Bitte mindestens einen Auftrag wählen." });
  ids.forEach((jobId, index) => {
    const job = jobs().find((candidate) => candidate.id === jobId);
    if (ids.indexOf(jobId) !== index) faults.push({ field: `/jobs/${index}`, code: "duplicate", sentence: "Dieser Auftrag ist schon genannt." });
    else if (!job || job.state !== "submitted" || notWaiting(job)) faults.push({ field: `/jobs/${index}`, code: "wrong-state", sentence: "Der Auftrag wartet nicht auf eine Abnahme." });
  });
  faults.push(...defectFaults(input.reserved ?? [], null, false).map((fault) => ({ ...fault, field: fault.field.replace("/defects", "/reserved") })));
  if (faults.length > 0) throw new Refusal(422, "invalid-input", "Nichts wurde abgenommen.", faults);
  for (const jobId of ids) accept(jobOf(jobId), "person", "coordinator", today(), input.reserved ?? []);
  world.save();
  return { accepted: ids.length };
}

/** `GET /acceptances`: submitted jobs, marked first, then by date and reference. */
export function acceptances(query: URLSearchParams): C.Page<C.AcceptanceItem> & { total: number; marked: number } {
  const onlyMarked = query.get("marked") === "true";
  const found = jobs()
    .filter((job) => job.state === "submitted" && latestNotice(job.id) && (!onlyMarked || marked(job.id, job.state)))
    .map((job): C.AcceptanceItem => {
      const notice = latestNotice(job.id) as NoticeRow;
      return {
        job_id: job.id,
        reference: job.reference,
        job_type_label: JOB_TYPE_LABEL,
        postcode: job.postcode,
        street: job.street,
        location_label: job.location_label,
        house_number: job.house_number,
        firm: notice.firm,
        firm_name: notice.firm_name,
        submitted_at: notice.submitted_at,
        accept_by: notice.accept_by,
        working_days_left: workdaysLeft(today(), notice.accept_by),
        marks: marksOf(job.id).filter((mark) => !mark.seen),
        returns: returnsOf(job.id),
      };
    })
    .sort((a, b) => Number(b.marks.length > 0) - Number(a.marks.length > 0) || a.accept_by.localeCompare(b.accept_by) || a.reference.localeCompare(b.reference, "de", { numeric: true }));
  const start = Number(query.get("cursor") ?? 0);
  const limit = Math.min(Number(query.get("limit") ?? 50), 200);
  const waiting = jobs().filter((job) => job.state === "submitted" && latestNotice(job.id));
  return {
    items: found.slice(start, start + limit),
    next_cursor: start + limit < found.length ? String(start + limit) : null,
    total: found.length,
    marked: waiting.filter((job) => marked(job.id, job.state)).length,
  };
}

// ── What is owed ─────────────────────────────────────────────────────────────

type Item = {
  key: string;
  job: Job;
  kind: C.MoneyLine["kind"];
  item: keyof typeof PRICE;
  on: string;
  attempt: number | null;
  party: C.Coded | null;
  paid: boolean;
  owed: boolean;
  acceptBy: string | null;
  acceptedOn: string | null;
  how: string | null;
};

const sealedOf = (key: string) => db().sealed.find((row) => row.lines.some((line) => line.key === key));
/** Whether a sealed statement holds the failed visit. */
export const onStatement = (visitId: string) => Boolean(sealedOf(`visit:${visitId}:failed-visit`));
const sealedWeek = (firm: string, week: C.Week) => db().sealed.find((row) => row.firm === firm && row.week.id === week.id);

/** The items a job owes or will owe: its failed visits before the first submission, and the accepted job. */
function itemsOf(job: Job): Item[] {
  const items: Item[] = [];
  const first = noticesOf(job.id)[0];
  const ended = job.state === "accepted" || job.state === "settled" || job.state === "failed";
  for (const view of visit.visitViews(job.id)) {
    // An open dispute owes nothing until it is resolved.
    if (view.state !== "failed" || view.dispute?.state === "open" || (first && view.started_at >= first.submitted_at)) continue;
    const party = view.responsible ? { code: view.responsible.code, label: view.responsible.label } : { code: "nobody", label: "niemand" };
    items.push({ key: `visit:${view.id}:failed-visit`, job, kind: "failed-visit", item: "wasted-trip", on: berlinDay(Date.parse(view.started_at)), attempt: view.attempt, party, paid: TERMS.paid.includes(party.code), owed: ended, acceptBy: null, acceptedOn: null, how: null });
  }
  const notice = latestNotice(job.id);
  const acceptance = db().acceptances[job.id];
  // A notice whose objection returned the job promises nothing until the next submission.
  if (notice && (acceptance || !objectionOn(notice.id))) {
    items.push({
      key: `job:${job.id}:accepted`,
      job,
      kind: "accepted",
      item: "done",
      on: acceptance?.accepted_on ?? notice.accept_by,
      attempt: null,
      party: null,
      paid: true,
      owed: Boolean(acceptance),
      acceptBy: notice.accept_by,
      acceptedOn: acceptance?.accepted_on ?? null,
      how: acceptance ? HOW_LABEL[acceptance.how] : null,
    });
  }
  return items;
}

/** The week whose statement an owed, unsealed item lands on: its own, or this week's when its own is sealed. */
function placement(item: Item): { week: C.Week; carried: C.Week | null } {
  const own = weekOf(item.on);
  if (!sealedWeek(item.job.firm ?? FIRM.id, own)) return { week: own, carried: null };
  return { week: weekOf(today()), carried: own };
}

function stateOf(item: Item): C.LineState {
  if (!item.paid) return "not-paid";
  const sealed = sealedOf(item.key);
  if (sealed) return sealed.paid_on ? "paid" : "sealed";
  return item.owed ? "owed" : "expected";
}

const causeSentence = (item: Item) =>
  item.kind === "accepted" ? `Abgenommen am ${formatDate(item.on)}.` : `Besuch ${item.attempt ?? 1} am ${formatDate(item.on)} gescheitert, verantwortlich: ${item.party?.label ?? "niemand"}.`;

function moneyLine(item: Item): C.MoneyLine {
  const state = stateOf(item);
  const sealed = sealedOf(item.key);
  const { week } = sealed ? { week: sealed.week } : placement(item);
  const seal = sealed ? berlinDay(Date.parse(sealed.sealed_at)) : sealOn(week);
  const due = sealed ? sealed.due_on : dueOn(seal);
  const cents = item.paid ? PRICE[item.item] : 0;
  const amount = { cents, text: formatCents(cents) };
  const kw = weekShort(week);
  const sentence =
    state === "not-paid"
      ? `Nicht vergütet: ${causeSentence(item).replace(/\.$/, "")}.`
      : item.kind === "failed-visit"
        ? `${amount.text} Fehlfahrt · ${causeSentence(item)}${state === "paid" ? ` Bezahlt am ${formatDate(sealed?.paid_on ?? "")}.` : ""}`
        : state === "expected"
          ? `${amount.text} · Abnahme bis ${formatDate(item.acceptBy ?? item.on)} · Abrechnung ${kw} · zahlbar bis ${formatDate(due)}.`
          : state === "owed"
            ? `${amount.text} · abgenommen am ${formatDate(item.on)} (${item.how ?? ""}) · Abrechnung ${kw} wird am ${formatDate(seal)} abgeschlossen.`
            : state === "sealed"
              ? `${amount.text} · Abrechnung ${kw}, abgeschlossen am ${formatDate(seal)} · zahlbar bis ${formatDate(due)}.`
              : `${amount.text} · Abrechnung ${kw} · bezahlt am ${formatDate(sealed?.paid_on ?? "")}.`;
  return {
    key: item.key,
    kind: item.kind,
    item: item.item,
    item_label: ITEM_LABEL[item.item],
    amount,
    state,
    state_label: LINE_LABEL[state],
    sentence,
    accept_by: item.acceptBy,
    accepted_on: item.acceptedOn,
    week,
    statement_id: state === "not-paid" || state === "expected" ? null : sealed ? sealed.id : statementId(item.job.firm ?? FIRM.id, week),
    seal_on: seal,
    due_on: due,
    paid_on: sealed?.paid_on ?? null,
  };
}

export const moneyOf = (job: Job): C.JobMoney => ({ lines: itemsOf(job).map(moneyLine) });

/** The accepted job's line as the firm's street shows it; none before submission. */
export const firmLine = (job: Job): C.MoneyLine | null => {
  const item = itemsOf(job).find((candidate) => candidate.kind === "accepted");
  return item ? moneyLine(item) : null;
};

function statementLine(item: Item): C.StatementLine {
  const line = moneyLine(item);
  const { carried } = sealedOf(item.key) ? { carried: null } : placement(item);
  const firstObjection = db().lineObjections.find((objection) => objection.line_key === item.key);
  return {
    key: item.key,
    job_id: item.job.id,
    reference: item.job.reference,
    job_type: item.job.job_type,
    job_type_label: JOB_TYPE_LABEL,
    item: item.item,
    item_label: ITEM_LABEL[item.item],
    cause: { kind: item.kind, on: item.on, attempt: item.attempt, party: item.party, sentence: causeSentence(item) },
    unit: line.amount,
    quantity: 1,
    amount: line.amount,
    framework_version: FRAMEWORK_VERSION,
    catalog_version: item.job.catalog_version,
    carried_from: carried,
    objected_on: firstObjection ? berlinDay(Date.parse(firstObjection.created_at)) : null,
    why: `${JOB_TYPE_LABEL}, Posten „${ITEM_LABEL[item.item]}“: 1 × ${line.amount.text} nach Rahmenvertrag ${FRAMEWORK_VERSION.slice(0, 13)}…, weil ${item.kind === "accepted" ? `abgenommen am ${formatDate(item.on)}` : `Besuch ${item.attempt ?? 1} am ${formatDate(item.on)} gescheitert ist, verantwortlich: ${item.party?.label ?? "niemand"}`}.`,
  };
}

// ── Statements ───────────────────────────────────────────────────────────────

type Draft = { id: string; firm: string; week: C.Week; items: Item[] };

/** The open statements: owed items not on a sealed one, by firm and the week they land on. */
function drafts(): Draft[] {
  const found = new Map<string, Draft>();
  for (const job of jobs()) {
    for (const item of itemsOf(job)) {
      if (!item.owed || !item.paid || sealedOf(item.key)) continue;
      const { week } = placement(item);
      const firm = job.firm ?? FIRM.id;
      const id = statementId(firm, week);
      const draft = found.get(id) ?? { id, firm, week, items: [] };
      draft.items.push(item);
      found.set(id, draft);
    }
  }
  return [...found.values()];
}

const lineOrder = (a: C.StatementLine, b: C.StatementLine) => a.cause.on.localeCompare(b.cause.on) || a.reference.localeCompare(b.reference, "de", { numeric: true }) || a.key.localeCompare(b.key);
const sum = (lines: readonly C.StatementLine[]) => lines.reduce((total, line) => total + line.amount.cents, 0);

function objectionsOn(id: string): C.LineObjection[] {
  return db()
    .lineObjections.filter((objection) => objection.statement_id === id)
    .map(({ firm: _firm, reason, ...objection }) => ({ ...objection, reason: { code: reason, label: REASON_LABEL[reason] } }));
}

function summaryOf(id: string, firm: string, week: C.Week, lines: readonly C.StatementLine[], sealed: SealedRow | null): C.Statement {
  const seal = sealed ? berlinDay(Date.parse(sealed.sealed_at)) : sealOn(week);
  const due = sealed ? sealed.due_on : dueOn(seal);
  const state: C.StatementState = sealed ? (sealed.paid_on ? "paid" : "sealed") : today() <= week.to ? "open" : "review";
  const total = { cents: sum(lines), text: formatCents(sum(lines)) };
  const count = lines.length === 1 ? "1 Posten" : `${lines.length} Posten`;
  const objections = objectionsOn(id);
  return {
    id,
    firm,
    firm_name: firmName(firm),
    week,
    state,
    state_label: STATE_LABEL[state],
    line_count: lines.length,
    total,
    seal_on: seal,
    sealed_at: sealed?.sealed_at ?? null,
    due_on: due,
    paid_on: sealed?.paid_on ?? null,
    objections_open: objections.filter((objection) => !objection.answer).length,
    development: development(),
    digest: sealed?.digest ?? null,
    kid: sealed ? KID : null,
    key_fingerprint: sealed ? FINGERPRINT : null,
    notice: `Diese Abrechnung nennt die Nettobeträge aus dem Rahmenvertrag und ist keine Rechnung und keine Gutschrift; abgerechnet wird mit dem Beleg, den ${AUFTRAGGEBER.name} gesondert ausstellt.`,
    objections,
    sentence: sealed
      ? `Abgeschlossen am ${formatDate(seal)}: ${count}, ${total.text}, zahlbar bis ${formatDate(due)}.${sealed.paid_on ? ` Bezahlt am ${formatDate(sealed.paid_on)}.` : ""}`
      : `Vorläufig: ${count}, ${total.text}. Wird am ${formatDate(seal)} abgeschlossen.`,
  };
}

/** Every statement with its lines: the sealed ones as sealed, the drafts as computed now. */
function allStatements(): { statement: C.Statement; lines: C.StatementLine[] }[] {
  const sealed = db().sealed.map((row) => ({ statement: summaryOf(row.id, row.firm, row.week, row.lines, row), lines: row.lines }));
  const open = drafts().map((draft) => {
    const lines = draft.items.map(statementLine).sort(lineOrder);
    return { statement: summaryOf(draft.id, draft.firm, draft.week, lines, null), lines };
  });
  return [...sealed, ...open].sort((a, b) => b.statement.week.from.localeCompare(a.statement.week.from) || a.statement.firm_name.localeCompare(b.statement.firm_name, "de"));
}

const notAStatement = () => new Refusal(404, "not-found", "Diese Abrechnung gibt es nicht.");
function statementWith(id: string, firm?: string) {
  const found = allStatements().find((entry) => entry.statement.id === id && (!firm || entry.statement.firm === firm));
  if (!found) throw notAStatement();
  return found;
}
const summary = ({ digest: _d, kid: _k, key_fingerprint: _f, notice: _n, objections: _o, sentence: _s, ...rest }: C.Statement): C.StatementSummary => rest;

export function statements(query: URLSearchParams, firm?: string): C.Page<C.StatementSummary> {
  const [byFirm, state] = [query.get("firm"), query.get("state")];
  const found = allStatements()
    .map((entry) => entry.statement)
    .filter((statement) => (!firm || statement.firm === firm) && (!byFirm || statement.firm === byFirm) && (!state || statement.state === state));
  const start = Number(query.get("cursor") ?? 0);
  const limit = Math.min(Number(query.get("limit") ?? 50), 200);
  return { items: found.slice(start, start + limit).map(summary), next_cursor: start + limit < found.length ? String(start + limit) : null };
}

export const statement = (id: string, firm?: string): C.Statement => statementWith(id, firm).statement;

export function statementLines(id: string, query: URLSearchParams, firm?: string): C.Page<C.StatementLine> {
  const { lines } = statementWith(id, firm);
  const start = Number(query.get("cursor") ?? 0);
  const limit = Math.min(Number(query.get("limit") ?? 100), 500);
  return { items: lines.slice(start, start + limit), next_cursor: start + limit < lines.length ? String(start + limit) : null };
}

/** The CSV of a statement; a cell a spreadsheet would run as a formula starts with an apostrophe. */
export function statementCsv(id: string): string {
  const { lines } = statementWith(id);
  const cell = (value: string) => `"${(/^[=+\-@\t\r]/.test(value) ? `'${value}` : value).replace(/"/g, '""')}"`;
  const amount = (money: C.Money) => formatCents(money.cents).replace(" €", "").replace(/\./g, "");
  const rows = lines.map((line) =>
    [cell(line.reference), cell(line.job_type_label), cell(line.item_label), cell(line.cause.sentence), line.cause.on, amount(line.unit), String(line.quantity), amount(line.amount), cell(line.framework_version), cell(line.catalog_version), cell(line.objected_on ?? "")].join(";"),
  );
  return `\ufeffReferenz;Auftragsart;Posten;Grund;Datum;Einzelpreis;Menge;Betrag;Rahmenvertrag;Katalog;Widerspruch\r\n${rows.map((row) => `${row}\r\n`).join("")}`;
}

/** `POST /statements/{id}/paid` */
export function paid(id: string, paidOn: string): C.Statement {
  const row = db().sealed.find((candidate) => candidate.id === id);
  if (!row) {
    statementWith(id);
    throw new Refusal(409, "wrong-state", "Die Abrechnung ist noch nicht abgeschlossen.");
  }
  if (row.paid_on) {
    if (row.paid_on === paidOn) return statement(id);
    throw new Refusal(409, "wrong-state", `Für diese Abrechnung ist schon der ${formatDate(row.paid_on)} als Zahltag eingetragen.`);
  }
  const sealedDay = berlinDay(Date.parse(row.sealed_at));
  if (!/^\d{4}-\d{2}-\d{2}$/.test(paidOn ?? "")) throw new Refusal(422, "invalid-input", "Bitte ein Datum angeben.", [{ field: "/paid_on", code: "missing", sentence: "Bitte ein Datum angeben." }]);
  if (paidOn > today()) throw new Refusal(422, "invalid-input", "Das Datum liegt in der Zukunft.", [{ field: "/paid_on", code: "in-the-future", sentence: "Das Datum liegt in der Zukunft." }]);
  if (paidOn < sealedDay) throw new Refusal(422, "invalid-input", "Das Datum liegt vor dem Abschluss.", [{ field: "/paid_on", code: "before-sealing", sentence: "Das Datum liegt vor dem Abschluss." }]);
  row.paid_on = paidOn;
  world.event("statement.paid", row.id, { statement_id: row.id, firm: row.firm, paid_on: paidOn });
  world.save();
  return statement(id);
}

/** `POST /statements/{id}/objections/{objection_id}/answer`, once. */
export function answer(id: string, objectionId: string, text: string): C.LineObjection {
  statementWith(id);
  const objection = db().lineObjections.find((candidate) => candidate.id === objectionId && candidate.statement_id === id);
  if (!objection) throw world.notFound();
  if (objection.answer) throw new Refusal(409, "wrong-state", "Dieser Widerspruch ist schon beantwortet.");
  const trimmed = (text ?? "").trim();
  if (!trimmed) throw new Refusal(422, "invalid-input", "Bitte eine Antwort schreiben.", [{ field: "/text", code: "missing", sentence: "Bitte eine Antwort schreiben." }]);
  if (trimmed.length > MAX_NOTE) throw new Refusal(422, "invalid-input", "Höchstens 500 Zeichen.", [{ field: "/text", code: "too-long", sentence: "Höchstens 500 Zeichen." }]);
  objection.answer = { text: trimmed, created_at: world.iso(db().now) };
  world.save();
  return objectionsOn(id).find((candidate) => candidate.id === objectionId) as C.LineObjection;
}

/** `POST /firm/statements/{id}/objections` */
export function objectToLine(id: string, input: C.LineObjectionInput, firm = FIRM.id): C.LineObjection {
  const { lines, statement: found } = statementWith(id, firm);
  const faults: Schemas["Fault"][] = [];
  const reason = input.reason as C.LineObjectionReason;
  const note = input.note?.trim() || null;
  if (!(reason in REASON_LABEL)) faults.push({ field: "/reason", code: "not-a-reason", sentence: "Bitte einen Grund wählen." });
  const line = input.line_key ? lines.find((candidate) => candidate.key === input.line_key) : undefined;
  if (reason === "missing-line" ? input.line_key !== null : !line) faults.push({ field: "/line_key", code: "unknown-line", sentence: "Diesen Posten gibt es auf dieser Abrechnung nicht." });
  if ((reason === "other" || reason === "missing-line") && !note) faults.push({ field: "/note", code: "missing", sentence: "Bitte kurz beschreiben, was nicht stimmt." });
  if (note && note.length > MAX_NOTE) faults.push({ field: "/note", code: "too-long", sentence: "Höchstens 500 Zeichen." });
  if (faults.length > 0) throw new Refusal(422, "invalid-input", "Der Widerspruch ist so nicht vollständig.", faults);
  if (db().lineObjections.filter((candidate) => candidate.statement_id === id && candidate.firm === firm).length >= MAX_LINE_OBJECTIONS) {
    throw new Refusal(413, "limit", "Zu dieser Abrechnung habt ihr schon 20 Widersprüche geschickt.");
  }
  const row: LineObjectionRow = { id: world.id("lob"), statement_id: id, firm, line_key: input.line_key, reference: line?.reference ?? null, reason, note, created_at: world.iso(db().now), answer: null };
  db().lineObjections.push(row);
  const job = line ? jobOf(line.job_id) : null;
  if (job) record(job, job.state, "line-objected", `Widerspruch der Firma: ${REASON_LABEL[reason]}`);
  db().flags.push({ id: world.id("flag"), kind: "line-objected", job_id: job?.id ?? null, firm, statement_id: id, reason: REASON_LABEL[reason], sentence: `Widerspruch von ${found.firm_name} · ${found.week.label}`, created_at: row.created_at, seen_at: null });
  world.save();
  return objectionsOn(id).find((candidate) => candidate.id === row.id) as C.LineObjection;
}

// ── The passes ───────────────────────────────────────────────────────────────

function seal(draft: Draft, at: number) {
  const lines = draft.items.map(statementLine).sort(lineOrder);
  const sealedAt = world.iso(at);
  const sealedDay = berlinDay(at);
  const row: SealedRow = { id: draft.id, firm: draft.firm, firm_name: firmName(draft.firm), week: draft.week, sealed_at: sealedAt, due_on: dueOn(sealedDay), digest: digestOf(JSON.stringify(lines)), lines, paid_on: null };
  db().sealed.push(row);
  for (const item of draft.items) {
    if (item.kind === "accepted" && item.job.state === "accepted") record(item.job, "settled", "settled", `Abgerechnet (${draft.week.label})`);
  }
  world.event("statement.sealed", row.id, { statement_id: row.id, firm: row.firm, week: { id: row.week.id, from: row.week.from, to: row.week.to }, line_count: lines.length, sealed_at: sealedAt, due_on: row.due_on, digest: row.digest, href: `${location.origin}/api/v1/statements/${row.id}`, development: development() });
}

/** What the clock's pass does here: lapsed notices become acceptances, then each week past its review days is sealed. */
export function pass() {
  const now = today();
  for (const job of jobs()) {
    const notice = latestNotice(job.id);
    if (job.state === "submitted" && notice && notice.accept_by < now && !objectionOn(notice.id)) accept(job, "lapsed", "pass", notice.accept_by, []);
  }
  for (;;) {
    const due = drafts()
      .filter((draft) => sealOn(draft.week) <= now)
      .sort((a, b) => a.week.from.localeCompare(b.week.from))[0];
    if (!due) break;
    seal(due, dayStart(sealOn(due.week)) + 30_000);
  }
}

// ── The job as the Desk and the firm read it ─────────────────────────────────

/** What acceptance and money add to a job of the Desk. */
export function jobAdditions(job: Job) {
  const notice = latestNotice(job.id);
  return {
    accept_by: job.state === "submitted" && notice ? notice.accept_by : null,
    working_days_left: job.state === "submitted" && notice ? workdaysLeft(today(), notice.accept_by) : null,
    marked: marked(job.id, job.state),
    notice: notice ? publicNotice(notice) : null,
    notices: noticesOf(job.id).map(publicNotice),
    acceptance: acceptanceOf(job.id),
    objections: objectionsOf(job.id),
    marks: marksOf(job.id),
    returns: returnsOf(job.id),
    results: db()
      .visitResults.filter((row) => row.job_id === job.id)
      .map((row) => ({ shape: "device-change.v1", digest: row.digest, href: `${location.origin}/api/v1/jobs/${job.id}/results/${row.visit_id}`, created_at: row.created_at, visit_id: row.visit_id })),
    money: moneyOf(job),
  };
}

const jobView = (jobId: string) => world.jobView(jobId);

export const listAdditions = (job: Job) => ({ accept_by: job.state === "submitted" ? (latestNotice(job.id)?.accept_by ?? null) : null, marked: marked(job.id, job.state) });

/** The filters of the job list this feature adds. */
export function listFilter(query: URLSearchParams): (job: Job) => boolean {
  const reference = query.get("reference");
  const onlyMarked = query.get("marked") === "true";
  const record = query.get("record") === "true";
  return (job) => (!reference || job.reference === reference) && (!onlyMarked || marked(job.id, job.state)) && (!record || noticesOf(job.id).length > 0);
}
export const recordOrder = (a: Job, b: Job) => (latestNotice(b.id)?.submitted_at ?? "").localeCompare(latestNotice(a.id)?.submitted_at ?? "");

export function resultOf(jobId: string, visitId: string): Record<string, unknown> {
  jobOf(jobId);
  const found = db().visitResults.find((row) => row.job_id === jobId && row.visit_id === visitId);
  if (!found) throw new Refusal(404, "not-found", "Zu diesem Besuch gibt es kein Ergebnis.");
  return found.document;
}

export const firmAdditions = (job: Job) => ({ line: firmLine(job), rework: reworkOf(job) });
export const firmDetailAdditions = (job: Job) => ({ ...firmAdditions(job), notice: latestNotice(job.id) ? publicNotice(latestNotice(job.id) as NoticeRow) : null, acceptance: acceptanceOf(job.id), objections: objectionsOf(job.id), money: moneyOf(job) });

// ── Eingang ──────────────────────────────────────────────────────────────────

type Flag = visit.FlagRow;

/** A job flag's sentence as the Desk reads it now: a kept photo of a waiting job names its date. */
export function flagSentence(flag: Flag): string {
  const job = flag.job_id ? jobs().find((candidate) => candidate.id === flag.job_id) : undefined;
  const notice = job ? latestNotice(job.id) : undefined;
  if (flag.kind === "photo-kept" && job?.state === "submitted" && notice) return `${flag.sentence} ${lapseSentence(notice.accept_by)}`;
  return flag.sentence;
}

/** The Eingang row of a flag this feature added, or `undefined` when it is not one or has nothing to show. */
export function inboxItem(flag: Flag): C.InboxItem | null | undefined {
  const job = flag.job_id ? jobs().find((candidate) => candidate.id === flag.job_id) : undefined;
  const at = { since: flag.created_at, count: 1, ...NO_TARGET, flag_id: flag.id, statement_id: flag.statement_id ?? null };
  const title = job ? `${job.reference} · ${job.street} ${job.house_number}` : "";
  const show: C.InboxItem["action"] = { label: "Ansehen", kind: "show-job" };
  if (flag.kind === "sample") {
    const notice = job ? latestNotice(job.id) : undefined;
    if (!job || job.state !== "submitted" || !notice) return null;
    return { kind: "job-marked", title, reason: `Stichprobe: Bitte ansehen. ${lapseSentence(notice.accept_by)}`, action: show, ...at, job_id: job.id };
  }
  if (flag.kind === "photo-kept" && job) {
    const notice = latestNotice(job.id);
    const second = job.state === "submitted" && notice ? ` ${lapseSentence(notice.accept_by)}` : "";
    return { kind: "photo-kept", title, reason: `Foto mit Begründung behalten: ${flag.reason}.${second}`, action: show, ...at, job_id: job.id };
  }
  if (flag.kind === "returned-again" && job) return { kind: "job-returned-again", title, reason: flag.sentence, action: show, ...at, job_id: job.id };
  if (flag.kind === "line-objected" || flag.kind === "statement-refused") {
    const statementAction: C.InboxItem["action"] = { label: "Ansehen", kind: "show-statement" };
    return { kind: flag.kind, title: flag.sentence, reason: `${flag.reason}${flag.reason.endsWith(".") ? "" : "."}`, action: statementAction, ...at, job_id: job?.id ?? null, firm: flag.firm, firm_name: flag.firm ? firmName(flag.firm) : null };
  }
  return undefined;
}

// ── The Akte ─────────────────────────────────────────────────────────────────

const NO_RECORD = () => new Refusal(404, "not-found", "Für diesen Auftrag gibt es noch keine Akte.");

function nachweise(view: Schemas["VisitView"]): C.RecordNachweis[] {
  return [
    { subject: "firm", kind: "installateurverzeichnis", label: "Eintrag im Installateurverzeichnis", holder: view.firm_name, scope: "Netzbetreiber Musterstadt", valid_from: "2024-01-01", valid_until: "2027-12-31", rule: null },
    { subject: "person", kind: "elektrofachkraft", label: "Elektrofachkraft", holder: view.person?.name ?? "", scope: "Niederspannung", valid_from: "2023-05-01", valid_until: null, rule: "DE-DGUV-V3-3" },
  ];
}

/** The Akte of a job: `client` with marks, `firm` without. */
export function jobRecord(jobId: string, view: "client" | "firm"): C.JobRecord {
  const job = jobOf(jobId);
  if (view === "firm" && job.firm !== FIRM.id) throw world.notFound();
  const visits = visit.visitViews(jobId).filter((candidate) => candidate.state === "submitted" || candidate.state === "failed");
  if (noticesOf(jobId).length === 0 && visits.length === 0) throw NO_RECORD();
  const additions = jobAdditions(job);
  const lines = additions.money.lines;
  const accepted = lines.find((line) => line.kind === "accepted");
  const main = accepted ?? lines.find((line) => line.state !== "not-paid");
  const statementEntry = main?.statement_id ? allStatements().find((entry) => entry.statement.id === main.statement_id)?.statement : undefined;
  const firm = job.firm_name ?? FIRM.name;
  const type = JOB_TYPE_LABEL;

  const submitted = visits.filter((candidate) => candidate.state === "submitted").reverse();
  const refusedVisit = visits.find((candidate) => candidate.eligibility && (!candidate.eligibility.firm.eligible || !candidate.eligibility.person.eligible));
  const allowed: C.Answer = refusedVisit
    ? {
        state: "no",
        sentence: `Nein: ${firm} durfte am ${formatDate(berlinDay(Date.parse(refusedVisit.started_at)))} ${type} nicht ausführen: ${[...(refusedVisit.eligibility?.firm.reasons ?? []), ...(refusedVisit.eligibility?.person.reasons ?? [])][0]?.sentence ?? ""}`,
        until: null,
      }
    : {
        state: "yes",
        sentence: `Ja: ${(submitted.length ? submitted : [...visits].reverse())
          .map((candidate) => `${firm} und ${candidate.person?.name ?? ""} durften am ${formatDate(berlinDay(Date.parse(candidate.started_at)))} ${type} ausführen`)
          .join("; ")}.`,
        until: null,
      };

  const notice = latestNotice(jobId);
  const acceptance = additions.acceptance;
  const lastObjection = additions.objections.at(-1);
  const done: C.Answer =
    acceptance && notice
      ? {
          state: "yes",
          sentence: `Ja: eingereicht am ${formatDate(notice.submitted_at)}, abgenommen am ${formatDate(acceptance.accepted_on)} (${acceptance.how.label})${acceptance.reserved.length ? `, unter Vorbehalt: ${acceptance.reserved.map((defect) => defect.label).join(", ")}` : ""}.`,
          until: null,
        }
      : job.state === "failed"
        ? { state: "no", sentence: `Nein: Der Auftrag ist gescheitert: ${visits.at(-1)?.outcome?.label ?? ""}.`, until: null }
        : job.state === "submitted" && notice
          ? { state: "open", sentence: `Noch offen: eingereicht am ${formatDate(notice.submitted_at)}; ohne Einwand gilt er am ${formatDate(notice.accept_by)} als abgenommen.`, until: notice.accept_by }
          : {
              state: "open",
              sentence: lastObjection
                ? `Noch offen: zurückgegeben am ${formatDate(lastObjection.created_at)} wegen ${lastObjection.defects.map((defect) => defect.label).join(", ")}; Nacharbeit steht aus.`
                : "Noch offen: Der Auftrag ist noch nicht eingereicht.",
              until: null,
            };

  const owed: C.Answer = !main
    ? { state: job.state === "failed" ? "no" : "open", sentence: job.state === "failed" ? "Nichts: Kein Besuch wird vergütet." : `Noch offen: ${formatCents(PRICE.done)} nach Abnahme der Nacharbeit.`, until: null }
    : main.state === "sealed" || main.state === "paid"
      ? { state: "yes", sentence: `${main.amount.text}, Abrechnung ${weekShort(main.week)}, abgeschlossen am ${formatDate(main.seal_on)}, zahlbar bis ${formatDate(main.due_on)}${main.paid_on ? `, bezahlt am ${formatDate(main.paid_on)}` : ""}.`, until: null }
      : main.state === "owed"
        ? { state: "open", sentence: `${main.amount.text}, Abrechnung ${weekShort(main.week)} wird am ${formatDate(main.seal_on)} abgeschlossen.`, until: main.seal_on }
        : { state: "open", sentence: `Noch offen: ${main.amount.text} nach Abnahme, voraussichtlich Abrechnung ${weekShort(main.week)}, zahlbar bis ${formatDate(main.due_on)}.`, until: main.accept_by };

  return {
    job: { id: job.id, reference: job.reference, job_type: job.job_type, job_type_label: type, catalog_version: job.catalog_version, firm: job.firm ?? FIRM.id, firm_name: firm, state: { code: job.state, label: job.state_label } },
    as_of: world.iso(db().now),
    development: development(),
    answers: { allowed, done, owed },
    allowed: {
      visits: [...visits].reverse().map((candidate) => ({
        visit_id: candidate.id,
        attempt: candidate.attempt,
        day: berlinDay(Date.parse(candidate.started_at)),
        person_name: candidate.person?.name ?? "",
        eligibility: candidate.eligibility ?? { firm: visit.personEligibility("", berlinDay(Date.parse(candidate.started_at))), person: visit.personEligibility("", berlinDay(Date.parse(candidate.started_at))) },
        nachweise: nachweise(candidate),
      })),
    },
    done: { visits, notices: additions.notices, acceptance, objections: additions.objections, results: additions.results, marks: view === "client" ? additions.marks : [] },
    owed: {
      lines,
      statement: statementEntry
        ? { id: statementEntry.id, week: statementEntry.week, state: { code: statementEntry.state, label: statementEntry.state_label }, sealed_at: statementEntry.sealed_at, digest: statementEntry.digest, kid: statementEntry.kid, due_on: statementEntry.due_on, paid_on: statementEntry.paid_on }
        : null,
    },
    key: { kid: KID, fingerprint: FINGERPRINT, development: development() },
  };
}

// ── The bundle: a small ZIP of stored entries ────────────────────────────────

const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (bytes: Uint8Array) => {
  let c = 0xffffffff;
  for (const byte of bytes) c = (CRC_TABLE[(c ^ byte) & 0xff] ?? 0) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};

/** A ZIP of stored entries, names sorted, every time the same for the same files. */
export function zip(files: Record<string, string>): Uint8Array<ArrayBuffer> {
  const encoder = new TextEncoder();
  const parts: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  const header = (size: number) => new DataView(new ArrayBuffer(size));
  for (const name of Object.keys(files).sort()) {
    const nameBytes = encoder.encode(name);
    const data = encoder.encode(files[name]);
    const crc = crc32(data);
    const local = header(30);
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(4, 20, true);
    local.setUint16(12, 0x0021, true);
    local.setUint32(14, crc, true);
    local.setUint32(18, data.length, true);
    local.setUint32(22, data.length, true);
    local.setUint16(26, nameBytes.length, true);
    parts.push(new Uint8Array(local.buffer), nameBytes, data);
    const entry = header(46);
    entry.setUint32(0, 0x02014b50, true);
    entry.setUint16(4, 20, true);
    entry.setUint16(6, 20, true);
    entry.setUint16(14, 0x0021, true);
    entry.setUint32(16, crc, true);
    entry.setUint32(20, data.length, true);
    entry.setUint32(24, data.length, true);
    entry.setUint16(28, nameBytes.length, true);
    entry.setUint32(42, offset, true);
    central.push(new Uint8Array(entry.buffer), nameBytes);
    offset += 30 + nameBytes.length + data.length;
  }
  const centralSize = central.reduce((total, part) => total + part.length, 0);
  const end = header(22);
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, central.length / 2, true);
  end.setUint16(10, central.length / 2, true);
  end.setUint32(12, centralSize, true);
  end.setUint32(16, offset, true);
  const all = [...parts, ...central, new Uint8Array(end.buffer)];
  const out = new Uint8Array(all.reduce((total, part) => total + part.length, 0));
  let at = 0;
  for (const part of all) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

const escapeHtml = (value: string) => value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");

/** The bundle of a job's Akte and its server file name. */
export function bundle(jobId: string): { bytes: Uint8Array<ArrayBuffer>; name: string } {
  const found = jobRecord(jobId, "client");
  // The bundle carries no typed note.
  const plain = { ...found, done: { ...found.done, visits: found.done.visits.map((view) => ({ ...view, note: null })), objections: found.done.objections.map((objection) => ({ ...objection, note: null })) } };
  const json = JSON.stringify(plain);
  const page = [
    `<!doctype html><html lang="de"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="script-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'"><title>Akte ${escapeHtml(found.job.reference)}</title></head><body>`,
    `<h1>Akte ${escapeHtml(found.job.reference)}</h1>`,
    ...(["allowed", "done", "owed"] as const).map((key) => `<p>${escapeHtml(found.answers[key].sentence)}</p>`),
    "</body></html>",
  ].join("");
  const manifest = JSON.stringify({ format: "fieldlink-record/1", kid: KID, development: development(), files: { "record.html": digestOf(page), "record.json": digestOf(json) } });
  const bytes = zip({ "record.json": json, "record.html": page, "manifest.json": manifest, signature: btoa(digestOf(manifest)).replace(/=+$/, "") });
  return { bytes, name: `akte-${found.job.reference.replace(/[^A-Za-z0-9_-]/g, "-")}-${today()}.zip` };
}

// ── Play: the road to a state in one request ────────────────────────────────

const PLAY_ORDER: C.PlayStep[] = ["taken", "submitted", "accepted", "sealed"];
const PLAY_TITLE: Record<C.PlayStep, string> = { taken: "Paket vergeben", submitted: "Eingereicht", accepted: "Abgenommen", sealed: "Abgeschlossen" };

export type PlayHooks = { importList: () => void; take: () => void; submit: () => Job | null };

/** `POST /dev/play`: each step only when its state is not reached. */
export function play(until: C.PlayStep, hooks: PlayHooks): C.PlayReport {
  if (!PLAY_ORDER.includes(until)) throw new Refusal(422, "invalid-input", "Diesen Zustand gibt es nicht.", [{ field: "/until", code: "not-a-state", sentence: "Diesen Zustand gibt es nicht." }]);
  const steps: C.PlayReport["steps"] = [];
  const clock = () => world.iso(db().now);
  const reachedOf = (): C.PlayStep | "imported" | "none" => {
    const job = jobs().find((candidate) => noticesOf(candidate.id).length > 0);
    if (job && db().sealed.some((row) => row.lines.some((line) => line.job_id === job.id))) return "sealed";
    if (job && (job.state === "accepted" || job.state === "settled")) return "accepted";
    if (job) return "submitted";
    if (db().packages.some((pkg) => pkg.state === "taken")) return "taken";
    return jobs().length > 0 ? "imported" : "none";
  };
  const rank = (state: string) => PLAY_ORDER.indexOf(state as C.PlayStep);
  const before = reachedOf();
  if (rank(before) >= rank(until)) {
    steps.push({ step: "already", heading: "Schon erreicht", clock: clock(), sentences: [`Schon erreicht: ${PLAY_TITLE[until]}.`] });
  } else {
    if (before === "none") {
      hooks.importList();
      steps.push({ step: "imported", heading: "Importiert", clock: clock(), sentences: [`${jobs().length} Aufträge importiert.`] });
    }
    if (rank(before) < rank("taken")) {
      hooks.take();
      steps.push({ step: "taken", heading: "Paket vergeben", clock: clock(), sentences: [`Paket an ${FIRM.name} vergeben und angenommen.`, `${FIRM.name} darf ${JOB_TYPE_LABEL} am ${formatDate(today())} ausführen.`] });
    }
    if (rank(until) >= rank("submitted") && rank(before) < rank("submitted")) {
      const job = hooks.submit();
      const notice = job ? latestNotice(job.id) : undefined;
      if (job && notice) {
        const line = firmLine(job);
        steps.push({
          step: "submitted",
          heading: "Eingereicht",
          clock: clock(),
          sentences: [
            `Jonas Keller hat ${job.reference} am ${formatDate(notice.submitted_at)} eingereicht. Alle Nachweise sind da.`,
            `Abnahme bis ${formatDate(notice.accept_by)}: ${TERMS.acceptance} Arbeitstage in Nordrhein-Westfalen.`,
            `Erwartet: ${line?.amount.text ?? ""} in der Abrechnung ${line?.week.label ?? ""}, zahlbar bis ${formatDate(line?.due_on ?? "")}.`,
          ],
        });
      }
    }
    const job = jobs().find((candidate) => noticesOf(candidate.id).length > 0);
    if (job && rank(until) >= rank("accepted") && job.state === "submitted") {
      const notice = latestNotice(job.id) as NoticeRow;
      world.setNow(dayStart(addDays(notice.accept_by, 1)) + 5 * 60_000);
      steps.push({
        step: "accepted",
        heading: "Abgenommen",
        clock: clock(),
        sentences: [`Uhr auf ${formatDate(today())}, 00:05 gestellt.`, `${job.reference} gilt seit dem ${formatDate(notice.accept_by)} als abgenommen: Die Frist lief ohne Mangel ab.`],
      });
    }
    const line = job ? firmLine(job) : null;
    if (job && line && rank(until) >= rank("sealed") && line.state === "owed") {
      world.setNow(dayStart(line.seal_on) + 5 * 60_000);
      const sealed = db().sealed.find((row) => row.lines.some((candidate) => candidate.job_id === job.id));
      steps.push({
        step: "sealed",
        heading: "Abgeschlossen",
        clock: clock(),
        sentences: sealed
          ? [
              `Uhr auf ${formatDate(today())}, 00:05 gestellt.`,
              `Abrechnung ${sealed.week.label} für ${sealed.firm_name} abgeschlossen: ${sealed.lines.length === 1 ? "1 Posten" : `${sealed.lines.length} Posten`}, ${formatCents(sum(sealed.lines))}, zahlbar bis ${formatDate(sealed.due_on)}.`,
              `Prüfsumme ${sealed.digest.slice(0, 15)}… · signiert mit dem Entwicklungsschlüssel.`,
            ]
          : [`Uhr auf ${formatDate(today())}, 00:05 gestellt.`],
      });
    }
  }
  const job = jobs().find((candidate) => noticesOf(candidate.id).length > 0) ?? null;
  const line = job ? firmLine(job) : null;
  world.save();
  return {
    steps,
    job_id: job?.id ?? null,
    reference: job?.reference ?? null,
    statement_id: line?.statement_id ?? null,
    record_href: job ? `/desk/auftraege/${job.id}/akte` : null,
    reached: reachedOf(),
  };
}

// ── A world of statements, for looking at the screens ────────────────────────

/**
 * Four weeks of statements around the clock's day for the sample firm and one more
 * firm: one paid, one sealed with 500 lines, one in review and one open, a line
 * objection with and one without an answer, and a statement the pass could not seal.
 */
export function seedStatements() {
  const other = { id: "netzbau-nord", name: "Netzbau Nord GmbH" };
  db().firms[other.id] = other.name;
  const base = today();
  const weekBack = (weeks: number) => weekOf(addDays(base, -7 * weeks));
  const make = (firm: { id: string; name: string }, week: C.Week, count: number, start: number) => {
    for (let index = 0; index < count; index += 1) {
      const day = addDays(week.from, index % 5);
      const reference = `PM-${start + index}`;
      const job = {
        ...templateJob(),
        id: world.id("job"),
        reference,
        firm: firm.id,
        firm_name: firm.name,
        street: ["Am Markt", "Lindenweg", "Bahnhofstraße", "Kirchplatz"][index % 4] ?? "Am Markt",
        house_number: String(1 + (index % 40)),
        history: [],
        state: "submitted" as Job["state"],
        state_label: "Eingereicht",
      };
      db().jobs.push(job);
      const notice: NoticeRow = { id: world.id("ntc"), job_id: job.id, visit_id: world.id("vis"), submitted_at: world.iso(dayStart(addDays(day, -10)) + 9 * 3_600_000), accept_by: day, firm: firm.id, firm_name: firm.name, sentence: noticeSentence(firm.name, reference, day) };
      db().notices.push(notice);
      db().acceptances[job.id] = { notice_id: notice.id, accepted_on: day, how: "lapsed", reserved: [], by: "pass", recorded_at: world.iso(dayStart(addDays(day, 1)) + 300_000) };
      record(job, "accepted", "accepted", "Abgenommen", null, "pass");
    }
  };
  const sealPast = (firm: string, week: C.Week, paidOn: string | null) => {
    const draft = drafts().find((candidate) => candidate.firm === firm && candidate.week.id === week.id);
    if (!draft) return;
    seal(draft, dayStart(sealOn(week)) + 30_000);
    const row = db().sealed.at(-1);
    if (row && paidOn) row.paid_on = paidOn;
  };
  const paidWeek = weekBack(3);
  const sealedWeek = weekBack(2);
  const reviewWeek = weekBack(1);
  make(FIRM, paidWeek, 12, 9100);
  make(other, paidWeek, 6, 9200);
  make(FIRM, sealedWeek, 500, 9300);
  make(FIRM, reviewWeek, 4, 9900);
  make(FIRM, weekOf(base), 3, 9950);
  sealPast(FIRM.id, paidWeek, addDays(sealOn(paidWeek), 10));
  sealPast(other.id, paidWeek, null);
  sealPast(FIRM.id, sealedWeek, null);
  const sealedId = statementId(FIRM.id, sealedWeek);
  const firstLine = db().sealed.find((row) => row.id === sealedId)?.lines[0];
  if (firstLine) {
    objectToLine(sealedId, { line_key: firstLine.key, reason: "price-wrong", note: "Laut Rahmenvertrag 40,00 €." });
    const answered = db().lineObjections.at(-1);
    if (answered) answered.answer = { text: "Der Rahmenvertrag in der Fassung vom 01.11.2026 nennt 38,50 €.", created_at: world.iso(db().now) };
  }
  objectToLine(sealedId, { line_key: null, reason: "missing-line", note: "PM-4999 fehlt, erledigt am 05.11.2026." });
  db().flags.push({
    id: world.id("flag"),
    kind: "statement-refused",
    job_id: null,
    firm: other.id,
    statement_id: statementId(other.id, reviewWeek),
    reason: "Für Zählerwechsel Strom fehlt der Preis für ‚Erledigt‘.",
    sentence: `Abrechnung ${reviewWeek.label} · ${other.name} nicht abgeschlossen`,
    created_at: world.iso(db().now),
    seen_at: null,
  });
  world.save();
}

/** A job of the sample list's shape, for a world that has none yet. */
function templateJob(): Job {
  return {
    id: "",
    erased_at: null,
    agreed: null,
    work_order: null,
    day_request: null,
    household_link_at: null,
    reference: "",
    job_type: "zaehlerwechsel",
    job_type_name: "Zählerwechsel",
    state: "created",
    state_label: "Angelegt",
    location_label: null,
    street: "Am Markt",
    house_number: "1",
    postcode: "48143",
    town: "Musterstadt",
    customer_name: "A. Muster",
    serial: null,
    due: "2027-01-31",
    firm: FIRM.id,
    firm_name: FIRM.name,
    package_id: null,
    covered: true,
    document: { type: "zaehlerwechsel", reference: "", due: "2027-01-31", site: { street: "Am Markt", house_number: "1", postcode: "48143", town: "Musterstadt" }, customer: { name: "A. Muster" }, registers: [{ code: "1.8.0", unit: "kWh" }] },
    catalog_version: visit.CATALOG_VERSION,
    not_before: null,
    created_at: world.iso(db().now),
    history: [],
    failed_visits: 0,
    attempts_allowed: visit.ATTEMPTS,
  };
}
