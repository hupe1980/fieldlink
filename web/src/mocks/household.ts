// The mock's household page: a link per job, the page's allowlisted view and the
// household's wish for another day, as the interface's contract says the service
// decides them.
import type { Schemas } from "../api/lite";
import { formatDate } from "../i18n/format";
import { AUFTRAGGEBER, record, Refusal, world, type Job } from "./db";
import { addDays, isWorkday, today } from "./money";
import { alternativeOf, openVisit, slotOf, takenOf } from "./visit";

type Household = Schemas["Household"];
type LinkRow = { job_id: string; created_at: string; ended_at: string | null };

export type State = { householdLinks: Record<string, LinkRow> };
export const fresh = (): State => ({ householdLinks: {} });

const DAY = 86_400_000;
const CHOOSABLE = 20;
const MOST_DAYS = 3;
const MOST_PER_DAY = 5;
const OPEN = new Set<Job["state"]>(["created", "offered", "placed", "unplaced"]);
const PHONE = "0800 1234 560";
const EMAIL = "messwesen@stadtwerke-musterstadt.example";

const db = () => world.db;
const gone = () => new Refusal(404, "not-found", "Dieser Link gilt nicht mehr. Ein neuer kommt vom Auftraggeber.");
const utc = (day: string) => Date.parse(`${day}T00:00:00Z`);
const next = (day: string) => new Date(utc(day) + DAY).toISOString().slice(0, 10);

/** 256 bits as 43 base64url characters, as the service makes them. */
function newKey(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

export function makeLink(jobId: string, origin: string): Schemas["HouseholdLink"] {
  const job = world.jobOf(jobId);
  if (!OPEN.has(job.state) || job.erased_at) throw new Refusal(409, "wrong-state", "Für einen beendeten oder gelöschten Auftrag gibt es keinen Termin-Link.");
  const at = world.iso(db().now);
  for (const row of Object.values(db().householdLinks)) if (row.job_id === jobId && !row.ended_at) row.ended_at = at;
  const key = newKey();
  db().householdLinks[key] = { job_id: jobId, created_at: at, ended_at: null };
  job.household_link_at = at;
  world.save();
  return { url: `${origin}/t/${key}`, created_at: at };
}

function linked(key: string): Job {
  const row = db().householdLinks[key];
  if (!row || row.ended_at) throw gone();
  const job = world.jobOf(row.job_id);
  const ended = job.history.findLast((entry) => entry.to !== entry.from && !OPEN.has(entry.to as Job["state"]));
  if (job.erased_at || (!OPEN.has(job.state) && ended && db().now - Date.parse(ended.at) > 14 * DAY)) throw gone();
  return job;
}

function choosable(job: Job): string[] {
  const days: string[] = [];
  for (let day = next(today()); day <= job.due && days.length < CHOOSABLE; day = next(day)) {
    if ((!job.not_before || day >= job.not_before) && isWorkday(day)) days.push(day);
  }
  return days;
}

const STATE: Record<Job["state"], Household["state"]> = {
  created: "open",
  offered: "open",
  placed: "open",
  unplaced: "open",
  submitted: "done",
  accepted: "done",
  settled: "done",
  cancelled: "cancelled",
  failed: "failed",
};

function view(job: Job): Household {
  const open = OPEN.has(job.state);
  const days = open ? choosable(job) : [];
  return {
    anrede: "sie",
    auftraggeber: { name: AUFTRAGGEBER.name, phone: PHONE, email: EMAIL },
    job_type_name: job.job_type_name,
    client_owned: Boolean(job.client_owned),
    firm_name: job.state === "placed" || !open ? job.firm_name : null,
    state: STATE[job.state],
    agreed: open ? job.agreed : null,
    period: { first: job.not_before ?? null, last: job.due },
    request: open ? job.day_request : null,
    choosable: days,
    requestable: open && !openVisit(job.id) && days.length > 0,
    alternative: open ? alternativeView(job) : null,
  };
}

/** The Ersatztermin as the household may see it: its slot and whether it can still be taken, never how many places it has. */
function alternativeView(job: Job): Household["alternative"] {
  const row = alternativeOf(job);
  if (!row || !job.agreed) return null;
  const slot = { on: row.day, from: row.from, until: row.until, half_day: row.half_day };
  if (job.took_alternative) return { ...slot, take_until: null, state: "taken" };
  const free = today() < job.agreed.on && takenOf(row.id) < row.places;
  return { ...slot, take_until: addDays(job.agreed.on, -1), state: free ? "free" : "gone" };
}

/** The household takes the Ersatztermin: its day becomes the agreed one, for this job alone. */
export function take(key: string): Household {
  const job = linked(key);
  if (!OPEN.has(job.state) || openVisit(job.id)) throw new Refusal(409, "wrong-state", "Für diesen Auftrag sind keine Terminwünsche mehr möglich.");
  const row = alternativeOf(job);
  if (!row || !job.agreed) throw new Refusal(409, "wrong-state", "Für diesen Termin gibt es keinen Ersatztermin.");
  if (job.took_alternative) return view(job);
  if (today() >= job.agreed.on) throw new Refusal(409, "wrong-state", `Der Ersatztermin war bis zum ${formatDate(addDays(job.agreed.on, -1))} wählbar. Der angekündigte Tag bleibt.`);
  if (takenOf(row.id) >= row.places) throw new Refusal(409, "conflict", "Der Ersatztermin ist inzwischen vergeben. Der angekündigte Tag bleibt; ein anderer Tag lässt sich unten wünschen.");
  job.agreed = { on: row.day, from: row.from, until: row.until, half_day: row.half_day, basis: "agreed", revision: null, alternative: null };
  job.took_alternative = true;
  job.day_request = null;
  const assignment = db().assignments[job.id];
  if (assignment) assignment.day = row.day;
  record(job, job.state, "alternative-taken", "Der Haushalt hat den Ersatztermin gewählt");
  world.event(
    "visit.scheduled",
    job.reference,
    { profile: "appointment@1", appointment: { id: job.id }, status: "confirmed", on: { date: row.day, zone: "Europe/Berlin" }, ...slotOf(row), performer: job.firm_name, extensions: { "de.fieldlink": { job_id: job.id, firm: job.firm, basis: "agreed" } } },
    job,
  );
  world.save();
  return view(job);
}

export const read = (key: string): Household => view(linked(key));

export function request(key: string, input: Schemas["DayRequestInput"]): Household {
  const job = linked(key);
  if (!OPEN.has(job.state)) throw new Refusal(409, "wrong-state", "Für diesen Auftrag sind keine Terminwünsche mehr möglich.");
  if (openVisit(job.id)) throw new Refusal(409, "wrong-state", "Der Besuch hat schon begonnen.");
  const offered = choosable(job);
  const faults: Schemas["Fault"][] = [];
  if (input.days.length === 0 || input.days.length > MOST_DAYS) faults.push({ field: "/days", code: "count", sentence: `Bitte einen bis ${MOST_DAYS} Tage wählen.` });
  const days: string[] = [];
  input.days.slice(0, MOST_DAYS).forEach((day, index) => {
    if (!offered.includes(day)) faults.push({ field: `/days/${index}`, code: "not-choosable", sentence: `${/^\d{4}-\d{2}-\d{2}$/.test(day) ? formatDate(day) : day.slice(0, 10)} ist nicht wählbar: bitte einen der angebotenen Tage wählen.` });
    else if (days.includes(day)) faults.push({ field: "/days", code: "twice", sentence: "Bitte jeden Tag nur einmal wählen." });
    else days.push(day);
  });
  const half = input.half_day ?? null;
  if (half !== null && half !== "morning" && half !== "afternoon") faults.push({ field: "/half_day", code: "unknown", sentence: "Bitte „vormittags“, „nachmittags“ oder keins von beidem wählen." });
  if (faults.length > 0) throw new Refusal(422, "invalid-input", "Der Terminwunsch lässt sich so nicht annehmen.", faults);
  const madeToday = job.history.filter((entry) => entry.cause === "day-requested" && entry.at.slice(0, 10) === today()).length;
  if (madeToday >= MOST_PER_DAY) throw new Refusal(429, "rate-limited", "Heute sind für diesen Termin keine weiteren Wünsche möglich, morgen wieder.");
  job.day_request = { days: days.sort(), half_day: half as Schemas["HalfDay"] | null, created_at: world.iso(db().now) };
  record(job, job.state, "day-requested", "Der Haushalt wünscht einen anderen Tag", null, "household");
  world.save();
  return view(job);
}

/** The firm agreed a day: the wish is answered. */
export function closeRequest(job: Job) {
  job.day_request = null;
}
