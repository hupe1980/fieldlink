// The mock's visit: the firm's workspace, a Monteur's day, visits with their
// photos, results and flags. It decides as the interface's contract says the
// service does; a photo is measured by the name its file carries.
import type * as C from "../api/contract";
import type { Schemas } from "../api/lite";
import { formatDate, formatNumber } from "../i18n/format";
import { STEPS } from "./catalog";
import { AUFTRAGGEBER, FIRM, NO_TARGET, record, Refusal, scenario, world, type Job } from "./db";
import * as money from "./money";
import { isJpeg, nameIn, samplePhoto } from "./photos";

type VisitView = Schemas["VisitView"];
type Photo = Schemas["Photo"];
type CaptureInput = Schemas["CaptureInput"];
type FirmJob = C.FirmJob;
type FieldJob = C.FieldJob;
type Eligibility = Schemas["Eligibility"];

export const CATALOG_VERSION = "2026.11.1";
/** The failed visit that ends a job of the sample job type. */
export const ATTEMPTS = 2;
const THRESHOLD = 100;
const MAX_PHOTO_BYTES = 6 * 1024 * 1024;
const MAX_UPLOADS = 40;
const DAY = 86_400_000;

type AlternativeRow = { id: string; day: string; from: string | null; until: string | null; half_day: Schemas["HalfDay"] | null; places: number };
type LinkRow = { key: string | null; state: "none" | "active" | "expired" | "revoked"; expires_at: string | null; created_at: string | null };
type VisitRow = {
  id: string;
  job_id: string;
  attempt: number;
  state: VisitView["state"];
  person: string;
  started_at: string;
  ended_at: string | null;
  /** When the phone says the Monteur finished; checked against the start and the clock. */
  finished_at?: string | null;
  captures: Record<string, CaptureInput> | null;
  end: Schemas["OutcomeInput"] | null;
  /** The ending request and its answer, so that the same request again gets the same answer. */
  replay: { body: string; answer: Schemas["VisitEnded"] } | null;
  /** The customer's dispute of a failed visit. */
  dispute?: { opened_at: string; note: string | null; resolved_at: string | null; party: Schemas["PartyCode"] | null } | null;
};
type PhotoRow = Photo & { visit_id: string; name: string };
export type FlagRow = Omit<Schemas["Flag"], "kind"> & {
  job_id: string | null;
  firm: string | null;
  kind: Schemas["Flag"]["kind"] | "firm-link-not-sent" | "sample" | "returned-again" | "line-objected" | "statement-refused";
  reason: string;
  statement_id?: string | null;
};

export type State = {
  sequences: Record<string, number>;
  firmLink: { key: string; expires_at: string } | null;
  people: Record<string, LinkRow>;
  assignments: Record<string, { person: string; day: string }>;
  visits: VisitRow[];
  photos: PhotoRow[];
  results: Record<string, { document: Record<string, unknown>; digest: string; created_at: string }>;
  flags: FlagRow[];
  alternatives: Record<string, AlternativeRow>;
};
export const fresh = (): State => ({ sequences: {}, firmLink: null, people: {}, assignments: {}, visits: [], photos: [], results: {}, flags: [], alternatives: {} });

/** The people the data directory holds for the firm; the third one's record has ended. */
export const PEOPLE = [
  { id: "jonas-keller", name: "Jonas Keller", until: null },
  { id: "kemal-aydin", name: "Kemal Aydın", until: null },
  { id: "lea-brandt", name: "Lea Brandt", until: "2026-10-31" },
] as const;

const db = () => world.db;
const berlinDay = (ms: number) => new Date(ms + 3_600_000).toISOString().slice(0, 10);
export const today = () => berlinDay(db().now);
const byNumber = new Intl.Collator("de-DE", { numeric: true });

const linkKey = (prefix: "flf_" | "flm_") => {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return prefix + btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
};
const digest = () => {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return `sha256:${[...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("")}`;
};

/** A photo's digest is, like the service's, the same for the same bytes; it has the form of a SHA-256, not its value. */
const digestOf = (file: Uint8Array) => {
  let hex = "";
  for (let seed = 0; seed < 8; seed += 1) {
    let hash = (0x811c9dc5 ^ seed) >>> 0;
    for (const byte of file) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
    hex += hash.toString(16).padStart(8, "0");
  }
  return `sha256:${hex}`;
};

// ── Who is asking ────────────────────────────────────────────────────────────

const unauthorised = () => new Refusal(401, "unauthorised", "Bitte melde dich an.");

/** The firm behind a firm link's key; every other key is refused alike. */
export function firmOf(bearer: string | null) {
  if (scenario() === "revoked-link" || !bearer || bearer !== db().firmLink?.key) throw unauthorised();
  return FIRM;
}

/** The person behind a Monteur link's key. */
export function personOf(bearer: string | null): string {
  const person = Object.keys(db().people).find((id) => db().people[id]?.state === "active" && db().people[id]?.key === bearer);
  if (scenario() === "revoked-link" || !bearer || !person) throw unauthorised();
  return person;
}

const personName = (id: string) => PEOPLE.find((person) => person.id === id)?.name ?? id;

/** Whether a person may do the sample job type on a day, with the reason when not. */
export function personEligibility(id: string, on: string): Eligibility {
  const person = PEOPLE.find((candidate) => candidate.id === id);
  const ended = person?.until && on > person.until ? person.until : null;
  return {
    catalog: CATALOG_VERSION,
    job: "zaehlerwechsel",
    on,
    eligible: !ended,
    reasons: ended
      ? [
          {
            code: "nachweis-expired",
            subject: "person",
            nachweis: "elektrofachkraft",
            scope: "niederspannung",
            until: ended,
            from: null,
            sentence: `Die Erklärung „Elektrofachkraft“ für ${person?.name ?? id} gilt seit dem ${formatDate(ended)} nicht mehr.`,
          },
        ]
      : [],
    from: null,
  };
}

const notEligible = (id: string, on: string, detail: string) => {
  const answer = personEligibility(id, on);
  return new Refusal(409, "not-eligible", detail, answer.reasons.map((reason) => ({ field: "/person", code: reason.code, sentence: reason.sentence })), { from: answer.from });
};

// ── The firm link ────────────────────────────────────────────────────────────

/** Give the firm a workspace link and write its e-mail, unless it has a live one. */
export function sendFirmLink(origin: string, pkg: Schemas["Package"], renew = false) {
  if (db().firmLink && !renew) return;
  const key = linkKey("flf_");
  const expires = world.iso(db().now + 90 * DAY);
  db().firmLink = { key, expires_at: expires };
  db().flags = db().flags.filter((flag) => flag.kind !== "firm-link-not-sent");
  const link = `${origin}/f#${key}`;
  const text = [
    "Hallo,",
    "",
    `ihr habt das Paket „${pkg.count} ${pkg.job_type_name}, ${pkg.postcodes[0]}–${pkg.postcodes.at(-1)}“ angenommen.`,
    "In eurem Arbeitsbereich seht ihr die Aufträge nach Straßen, gebt euren Monteuren",
    "einen Link und teilt ihnen Aufträge zu:",
    "",
    link,
    "",
    `Der Link gilt bis ${formatDate(expires)} und ist nur für euer Büro. Wer ihn hat, sieht die Adressen.`,
    "",
    AUFTRAGGEBER.name,
    "",
  ].join("\n");
  db().mail.unshift({
    id: world.id("mail"),
    to: "buero@elektro-meier.example",
    subject: `Euer Arbeitsbereich bei ${AUFTRAGGEBER.name}`,
    created_at: world.iso(db().now),
    text,
    html: `<!doctype html><html lang="de"><body><div style="max-width:600px;margin:0 auto;font-family:system-ui,sans-serif;line-height:1.5"><p>Hallo,</p><p>ihr habt das Paket „${pkg.count} ${pkg.job_type_name}“ angenommen. In eurem Arbeitsbereich seht ihr die Aufträge nach Straßen, gebt euren Monteuren einen Link und teilt ihnen Aufträge zu.</p><p><a href="${link}" style="display:inline-block;padding:14px 24px;background:#0b6e66;color:#ffffff;border-radius:10px;text-decoration:none;font-weight:600">Arbeitsbereich öffnen</a></p><p>Der Link gilt bis ${formatDate(expires)} und ist nur für euer Büro. Wer ihn hat, sieht die Adressen.</p><p>${AUFTRAGGEBER.name}</p></div></body></html>`,
    links: [link],
  });
}

/** The coordinator has a new link sent: the old one ends. */
export function renewFirmLink(firm: string, origin: string): Schemas["FirmLinkSent"] {
  if (firm !== FIRM.id) throw world.notFound();
  const pkg = db().packages.find((candidate) => candidate.state === "taken");
  if (!pkg || !db().jobs.some((job) => job.firm === firm && job.state === "placed")) {
    throw new Refusal(409, "wrong-state", "Bei dieser Firma liegt gerade kein Auftrag.");
  }
  sendFirmLink(origin, pkg, true);
  // A new link for the office ends every link the office gave out.
  for (const [id, link] of Object.entries(db().people)) if (link.state === "active") db().people[id] = { ...link, key: null, state: "revoked" };
  world.save();
  return { firm, expires_at: db().firmLink?.expires_at ?? "" };
}

/** For tests and the development pages: the link e-mail could not be sent. */
export function failFirmLink() {
  db().firmLink = null;
  db().flags.push({ id: world.id("flag"), kind: "firm-link-not-sent", job_id: null, firm: FIRM.id, reason: "", sentence: "", created_at: world.iso(db().now), seen_at: null });
  world.save();
}

/** A fresh firm key, as development mode hands one out. */
export function devFirmKey(): string {
  db().firmLink = { key: linkKey("flf_"), expires_at: world.iso(db().now + 90 * DAY) };
  world.save();
  return db().firmLink?.key ?? "";
}

// ── The firm's workspace ─────────────────────────────────────────────────────

const lastChange = (job: Job) => Date.parse(job.history.at(-1)?.at ?? job.created_at);
const firmJobs = () =>
  db()
    .jobs.filter((job) => job.firm === FIRM.id && (job.state === "placed" || (job.state !== "cancelled" && job.state !== "created" && job.state !== "offered" && job.state !== "unplaced" && db().now - lastChange(job) <= 14 * DAY)))
    .sort((a, b) => byNumber.compare(`${a.postcode} ${a.street} ${a.house_number}`, `${b.postcode} ${b.street} ${b.house_number}`));

/** The sample job type's policy: a meter change may be announced in writing two weeks ahead (MsbG § 38). A job marked `client_owned` stands for a repair whose window the Auftraggeber agrees itself. */
export const LEAD_DAYS = 14;
export const policyOf = (job?: Pick<Job, "client_owned">): Schemas["AppointmentPolicy"] =>
  job?.client_owned
    ? { policy: "client", window: true, lead_days: null, earliest_announced: null }
    : { policy: "notice", window: false, lead_days: LEAD_DAYS, earliest_announced: money.addDays(money.today(), LEAD_DAYS) };

export const alternativeOf = (job: Job): AlternativeRow | undefined => (job.alternative_id ? db().alternatives?.[job.alternative_id] : undefined);
/** The live jobs that took the Ersatztermin: a cancelled or erased one gives its place back. */
export const takenOf = (alternativeId: string) => db().jobs.filter((job) => job.alternative_id === alternativeId && job.took_alternative && job.state !== "cancelled" && !job.erased_at).length;
function placesOf(job: Job): FirmJob["alternative_places"] {
  const alternative = alternativeOf(job);
  return alternative ? { places: alternative.places, taken: takenOf(alternative.id) } : null;
}
export const slotOf = (row: { from: string | null; until: string | null; half_day: Schemas["HalfDay"] | null }) =>
  row.from && row.until ? { from: row.from, until: row.until } : row.half_day ? { half_day: row.half_day } : {};

export const openVisit = (jobId: string) => db().visits.find((row) => row.job_id === jobId && row.state === "open");

/** The open visit's start and the phone's last contact: the start or the latest photo. */
function underWay(jobId: string): FirmJob["visit"] {
  const open = openVisit(jobId);
  if (!open) return null;
  const photos = db().photos.filter((photo) => photo.visit_id === open.id).map((photo) => photo.created_at);
  return { started_at: open.started_at, last_contact: [open.started_at, ...photos].sort().at(-1) ?? open.started_at };
}

const FIRM_LABEL: Record<FirmJob["state"], string> = { open: "offen", assigned: "zugeteilt", started: "begonnen", done: "erledigt", failed: "gescheitert" };

function firmJob(job: Job): FirmJob {
  const assignment = db().assignments[job.id];
  const state: FirmJob["state"] = job.state === "submitted" || job.state === "accepted" || job.state === "settled" ? "done" : job.state === "failed" ? "failed" : openVisit(job.id) ? "started" : assignment ? "assigned" : "open";
  return {
    id: job.id,
    reference: job.reference,
    agreed: job.agreed,
    day_request: job.state === "placed" ? (job.day_request ?? null) : null,
    location_label: job.location_label,
    job_type: job.job_type,
    job_type_name: job.job_type_name,
    street: job.street,
    house_number: job.document.site.house_number,
    addition: job.document.site.addition ?? null,
    postcode: job.postcode,
    town: job.town,
    customer_name: job.customer_name,
    serial: job.serial ?? null,
    install: job.document.install ?? null,
    not_before: job.not_before ?? null,
    due: job.due,
    state,
    state_label: FIRM_LABEL[state],
    failed_visits: job.failed_visits,
    attempts_allowed: job.attempts_allowed,
    assignment: assignment && job.state === "placed" ? { person: assignment.person, name: personName(assignment.person), day: assignment.day } : null,
    visit: underWay(job.id),
    policy: policyOf(job),
    alternative_places: placesOf(job),
    ...money.firmAdditions(job),
  };
}

const count = (jobs: FirmJob[]) => ({
  open: jobs.filter((job) => job.state === "open").length,
  assigned: jobs.filter((job) => job.state === "assigned" || job.state === "started").length,
  done: jobs.filter((job) => job.state === "done").length,
  failed: jobs.filter((job) => job.state === "failed").length,
});

export function firmHome(): Schemas["FirmHome"] {
  return {
    firm: { id: FIRM.id, name: FIRM.name },
    auftraggeber: { name: AUFTRAGGEBER.name },
    link_expires_at: db().firmLink?.expires_at ?? world.iso(db().now),
    clock: { now: world.iso(db().now), simulated: true },
    development: scenario() !== "production",
    counts: count(firmJobs().map(firmJob)),
  };
}

export function firmStreets(): Schemas["FirmStreetList"] {
  const streets = new Map<string, FirmJob[]>();
  for (const job of firmJobs().map(firmJob)) streets.set(`${job.postcode} ${job.street}`, [...(streets.get(`${job.postcode} ${job.street}`) ?? []), job]);
  return {
    items: [...streets.values()].map((jobs) => ({
      postcode: jobs[0]?.postcode ?? "",
      street: jobs[0]?.street ?? "",
      town: jobs[0]?.town ?? "",
      ...count(jobs),
      wishes: jobs.filter((job) => job.day_request && job.state !== "done" && job.state !== "failed").length,
      earliest_due: jobs.filter((job) => job.state !== "done" && job.state !== "failed").map((job) => job.due).sort()[0] ?? null,
    })),
  };
}

export function firmJobList(query: URLSearchParams): Schemas["FirmJobList"] {
  const [postcode, street, state, person, day] = ["postcode", "street", "state", "person", "day"].map((name) => query.get(name));
  const found = firmJobs()
    .map(firmJob)
    .filter(
      (job) =>
        (query.get("site_only") !== "true" || Boolean(job.location_label)) &&
        (!postcode || job.postcode === postcode) &&
        (!street || job.street === street) &&
        (!state || job.state === state) &&
        (!person || job.assignment?.person === person) &&
        (!day || job.assignment?.day === day),
    );
  const start = Number(query.get("cursor") ?? 0);
  const limit = Math.min(Number(query.get("limit") ?? 100), 500);
  return { items: found.slice(start, start + limit), next_cursor: start + limit < found.length ? String(start + limit) : null };
}

const firmJobOf = (jobId: string): Job => {
  const job = firmJobs().find((candidate) => candidate.id === jobId);
  if (!job) throw world.notFound();
  return job;
};

export const firmJobDetail = (jobId: string): C.FirmJobDetail => {
  const job = firmJobOf(jobId);
  return { ...firmJob(job), visits: visitViews(jobId), ...money.firmDetailAdditions(job) };
};

export function firmPeople(): Schemas["FirmPersonList"] {
  const placed = firmJobs().some((job) => job.state === "placed");
  return {
    items: [...PEOPLE]
      .sort((a, b) => a.name.localeCompare(b.name, "de"))
      .map((person) => {
        const answer = personEligibility(person.id, today());
        const link = db().people[person.id];
        const state = link?.state === "active" && link.expires_at && Date.parse(link.expires_at) <= db().now ? "expired" : (link?.state ?? "none");
        return {
          person: person.id,
          name: person.name,
          eligibility: placed ? [{ job_type: "zaehlerwechsel", job_type_name: "Zählerwechsel Strom", eligible: answer.eligible, reasons: answer.reasons, from: answer.from ?? null }] : [],
          link: { state, expires_at: link?.expires_at ?? null, created_at: link?.created_at ?? null },
        };
      }),
  };
}

const knownPerson = (id: string) => {
  const person = PEOPLE.find((candidate) => candidate.id === id);
  if (!person) throw world.notFound();
  return person;
};

/** A new link for a person of the firm; the previous one ends. The address is in this answer and nowhere else. */
export function createMonteurLink(id: string, origin: string): Schemas["MonteurLink"] {
  const person = knownPerson(id);
  const key = linkKey("flm_");
  const expires = world.iso(db().now + 30 * DAY);
  db().people[id] = { key, state: "active", expires_at: expires, created_at: world.iso(db().now) };
  world.save();
  return { person: id, name: person.name, url: `${origin}/einsatz#${key}`, expires_at: expires };
}

/** End a visit as not begun: no attempt, no event, its photos gone. */
function endAsNotBegun(row: VisitRow) {
  const job = world.jobOf(row.job_id);
  Object.assign(row, { state: "abandoned", ended_at: world.iso(db().now) });
  db().photos = db().photos.filter((photo) => photo.visit_id !== row.id);
  record(job, job.state, "visit-abandoned", "Besuch doch nicht begonnen");
}

/** The link ends, and with it a visit the person had begun. A person the entry no longer holds is matched by the stored link. */
export function revokeMonteurLink(id: string) {
  const link = db().people[id];
  if (!link) knownPerson(id);
  if (link && link.state === "active") db().people[id] = { ...link, key: null, state: "revoked" };
  for (const row of db().visits.filter((visit) => visit.person === id && visit.state === "open")) endAsNotBegun(row);
  world.save();
}

export function assign(input: Schemas["AssignmentInput"]): Schemas["AssignmentResult"] {
  const person = knownPerson(input.person);
  const street = input.street;
  const targets = street
    ? firmJobs().filter((job) => job.postcode === street.postcode && job.street === street.street && job.state === "placed" && !openVisit(job.id))
    : (input.jobs ?? []).map((jobId) => firmJobOf(jobId));
  if (targets.length > 500) throw new Refusal(413, "limit", "Höchstens 500 Aufträge auf einmal.");
  if (!personEligibility(input.person, input.day).eligible) {
    throw notEligible(input.person, input.day, `${person.name} darf Zählerwechsel Strom am ${formatDate(input.day)} nicht ausführen.`);
  }
  const faults: Schemas["Fault"][] = [];
  if (input.day < today()) faults.push({ field: "/day", code: "in-the-past", sentence: "Der Tag liegt in der Vergangenheit." });
  const announced = input.announced ?? null;
  const stated = input.agreed ?? announced;
  if (input.agreed && announced) faults.push({ field: "/announced", code: "one-of", sentence: "Ein Tag ist entweder mit dem Haushalt vereinbart oder schriftlich angekündigt, nicht beides." });
  const window = stated ? { from: stated.from ?? null, until: stated.until ?? null, half_day: stated.half_day ?? null } : null;
  const fits = (slot: NonNullable<typeof window>) =>
    slot.half_day ? !slot.from && !slot.until : (!slot.from && !slot.until) || Boolean(slot.from && slot.until && slot.from < slot.until);
  const windowFault = "Bitte beide Uhrzeiten als SS:MM angeben, „bis“ nach „von“, oder einen halben Tag, oder nichts davon.";
  if (window && !fits(window)) faults.push({ field: input.agreed ? "/agreed" : "/announced", code: "window", sentence: windowFault });
  const other = announced ? { from: announced.alternative.from ?? null, until: announced.alternative.until ?? null, half_day: announced.alternative.half_day ?? null } : null;
  if (announced && other) {
    const earliest = money.addDays(money.today(), LEAD_DAYS);
    if (input.day < earliest) faults.push({ field: "/day", code: "too-early", sentence: `Eine Ankündigung von heute kann frühestens den ${formatDate(earliest)} nennen: sie muss mindestens zwei Wochen vorher beim Haushalt sein (MsbG § 38).` });
    if (announced.alternative.day < earliest) faults.push({ field: "/announced/alternative/day", code: "too-early", sentence: `Auch der Ersatztermin wird angekündigt und kann frühestens am ${formatDate(earliest)} liegen.` });
    else if (announced.alternative.day === input.day) faults.push({ field: "/announced/alternative/day", code: "same-day", sentence: "Der Ersatztermin muss ein anderer Tag sein als der angekündigte." });
    if (!fits(other)) faults.push({ field: "/announced/alternative", code: "window", sentence: windowFault });
    const places = announced.alternative.places;
    if (!Number.isInteger(places) || places < 1 || places > Math.max(1, targets.length)) {
      faults.push({ field: "/announced/alternative/places", code: "range", sentence: `Der Ersatztermin hat mindestens einen Platz und höchstens so viele, wie Aufträge angekündigt werden: hier ${formatNumber(Math.max(1, targets.length))}.` });
    }
  }
  targets.forEach((job, index) => {
    const owned = db().jobs.find((row) => row.id === job.id)?.client_owned;
    if (job.state !== "placed" || openVisit(job.id)) faults.push({ field: `/jobs/${index}`, code: "not-open", sentence: "Dieser Auftrag ist schon begonnen oder nicht mehr offen." });
    else if (owned && stated) {
      faults.push({ field: `/jobs/${index}`, code: "client-owned", sentence: "Den Termin für diese Arbeit vereinbart der Auftraggeber mit seinem Kunden; ihr teilt nur jemanden für diesen Tag ein." });
    }
    else if (!stated && job.agreed && job.agreed.on !== input.day) {
      const sentence = owned
        ? `Den ${formatDate(job.agreed.on)} hat der Auftraggeber mit dem Kunden vereinbart; nur er kann den Termin verlegen. Teilt jemanden für diesen Tag ein.`
        : `Mit dem Kunden ist der ${formatDate(job.agreed.on)} vereinbart. Vereinbart den neuen Tag mit ihm und wählt bei „Termin“ „Mit dem Kunden vereinbart“.`;
      faults.push({ field: `/jobs/${index}`, code: "agreed-elsewhere", sentence });
    }
    else if (job.not_before && input.day < job.not_before) {
      faults.push({ field: `/jobs/${index}`, code: "before-not-before", sentence: `Der Auftrag darf erst ab ${formatDate(job.not_before)} ausgeführt werden.` });
    }
  });
  if (faults.length > 0) throw new Refusal(422, "invalid-input", "Nichts wurde zugeteilt.", faults);
  const alternative: AlternativeRow | null = announced && other ? { id: world.id("alternative"), day: announced.alternative.day, ...other, places: announced.alternative.places } : null;
  if (alternative) db().alternatives = { ...db().alternatives, [alternative.id]: alternative };
  for (const job of targets) {
    db().assignments[job.id] = { person: input.person, day: input.day };
    const stored = db().jobs.find((row) => row.id === job.id);
    const next: Job["agreed"] = window
      ? { on: input.day, ...window, basis: alternative ? "notice" : "agreed", revision: null, alternative: alternative ? { on: alternative.day, from: alternative.from, until: alternative.until, half_day: alternative.half_day } : null }
      : null;
    // The firm stated what it agreed with the household: the wish is answered.
    if (stored && next) stored.day_request = null;
    // An announcement always writes: it brings a new Ersatztermin. An unchanged agreement does not.
    if (stored && next && (alternative || JSON.stringify(stored.agreed) !== JSON.stringify(next))) {
      stored.agreed = next;
      stored.alternative_id = alternative?.id ?? null;
      stored.took_alternative = false;
      if (alternative) record(stored, stored.state, "announced", "Termin schriftlich angekündigt, mit Ersatztermin");
      const extension = { job_id: stored.id, firm: FIRM.id, basis: next.basis, ...(alternative ? { alternative: { date: alternative.day, ...slotOf(alternative) } } : {}) };
      world.event(
        "visit.scheduled",
        stored.reference,
        { profile: "appointment@1", appointment: { id: stored.id }, status: "confirmed", on: { date: next.on, zone: "Europe/Berlin" }, ...slotOf(next), performer: FIRM.name, extensions: { "de.fieldlink": extension } },
        stored,
      );
    }
  }
  world.save();
  return { person: input.person, name: person.name, day: input.day, assigned: targets.length };
}

export function unassign(jobs: string[]): Schemas["UnassignResult"] {
  const targets = jobs.map((jobId) => firmJobOf(jobId));
  let removed = 0;
  let abandoned = 0;
  for (const job of targets) {
    const open = openVisit(job.id);
    if (open) {
      endAsNotBegun(open);
      abandoned += 1;
    }
    if (db().assignments[job.id]) removed += 1;
    delete db().assignments[job.id];
  }
  world.save();
  return { removed, abandoned };
}

// ── Einsatz ──────────────────────────────────────────────────────────────────

const OUTCOMES: Schemas["OutcomeDef"][] = [
  {
    code: "no-access",
    label: "Kein Zugang",
    photo: "required",
    ends_job: false,
    responsible: null,
    reasons: [
      { code: "room-locked", label: "Zählerraum verschlossen", responsible: { code: "customer", label: "Kunde" }, needs_note: false },
      { code: "meter-blocked", label: "Zähler verbaut oder zugestellt", responsible: { code: "customer", label: "Kunde" }, needs_note: false },
      { code: "access-refused", label: "Zutritt verweigert", responsible: { code: "customer", label: "Kunde" }, needs_note: false },
    ],
  },
  { code: "nobody-home", label: "Niemand angetroffen", photo: "optional", ends_job: false, responsible: { code: "nobody", label: "niemand" }, reasons: [] },
  {
    code: "finding",
    label: "Befund vor Ort",
    photo: "required",
    ends_job: true,
    responsible: null,
    reasons: [
      { code: "cabinet-not-compliant", label: "Zählerschrank nicht normgerecht", responsible: { code: "customer", label: "Kunde" }, needs_note: false },
      { code: "installation-damaged", label: "Anlage beschädigt", responsible: { code: "nobody", label: "niemand" }, needs_note: false },
      { code: "wrong-device", label: "Falscher Zähler vor Ort", responsible: { code: "client", label: "Auftraggeber" }, needs_note: false },
      { code: "unsafe", label: "Arbeiten nicht sicher möglich", responsible: { code: "nobody", label: "niemand" }, needs_note: false },
    ],
  },
  {
    code: "aborted",
    label: "Abgebrochen",
    photo: "optional",
    ends_job: false,
    responsible: null,
    reasons: [
      { code: "material-missing", label: "Material fehlt", responsible: { code: "firm", label: "Firma" }, needs_note: false },
      { code: "other", label: "Anderes", responsible: { code: "firm", label: "Firma" }, needs_note: true },
    ],
  },
];
const KEEP: Schemas["FieldHome"]["keep_reasons"] = [
  { code: "too-dark", label: "Zu dunkel im Raum", needs_note: false },
  { code: "no-space", label: "Kein Platz für Abstand", needs_note: false },
  { code: "glare", label: "Anzeige spiegelt", needs_note: false },
  { code: "other", label: "Anderes", needs_note: true },
];

const FIELD_LABEL: Record<FieldJob["state"], string> = { open: "offen", started: "begonnen", done: "erledigt", failed: "gescheitert" };
const lastVisit = (jobId: string) => db().visits.filter((row) => row.job_id === jobId && row.state !== "abandoned" && row.state !== "open").at(-1);

function fieldJob(job: Job, person: string): FieldJob {
  const visit = openVisit(job.id);
  const mine = visit?.person === person ? visit : undefined;
  const state: FieldJob["state"] = job.state === "submitted" || job.state === "accepted" || job.state === "settled" ? "done" : job.state === "failed" ? "failed" : mine ? "started" : "open";
  return {
    id: job.id,
    job_type: job.job_type,
    job_type_name: "Zählerwechsel Strom",
    catalog_version: job.catalog_version,
    reference: job.reference,
    customer_name: job.customer_name,
    serial: job.serial ?? null,
    install: job.document.install ?? null,
    due: job.due,
    day: db().assignments[job.id]?.day ?? berlinDay(Date.parse(lastVisit(job.id)?.ended_at ?? world.iso(db().now))),
    state,
    state_label: state === "failed" ? (OUTCOMES.find((outcome) => outcome.code === lastVisit(job.id)?.end?.outcome)?.label ?? FIELD_LABEL.failed) : FIELD_LABEL[state],
    failed_visits: job.failed_visits,
    attempts_allowed: job.attempts_allowed,
    visit: mine ? { id: mine.id, started_at: mine.started_at } : null,
    not_before: job.not_before ?? null,
    rework: money.reworkOf(job),
  };
}

/** His open assigned jobs, and those he ended on the given day. */
function jobsOf(person: string, day?: string): Job[] {
  return db().jobs.filter((job) => {
    const assignment = db().assignments[job.id];
    if (job.state === "placed") return assignment?.person === person && (!day || assignment.day === day);
    const ended = lastVisit(job.id);
    return job.state !== "cancelled" && ended?.person === person && berlinDay(Date.parse(ended.ended_at ?? "")) === (day ?? today());
  });
}

/** A Monteur's id: one per person, whichever link he opens with. */
export const monteurId = (person: string) => `0193a000-0000-7000-8000-${[...person].reduce((sum, char) => (sum * 31 + char.charCodeAt(0)) % 0xffffffffffff, 7).toString(16).padStart(12, "0")}`;

export function fieldHome(person: string): Schemas["FieldHome"] {
  const days = new Map<string, number>();
  for (const job of jobsOf(person)) if (job.state === "placed") days.set(db().assignments[job.id]?.day ?? "", (days.get(db().assignments[job.id]?.day ?? "") ?? 0) + 1);
  return {
    monteur: monteurId(person),
    person: { name: personName(person) },
    firm: { name: FIRM.name },
    auftraggeber: { name: AUFTRAGGEBER.name },
    link_expires_at: db().people[person]?.expires_at ?? "",
    clock: { now: world.iso(db().now), simulated: true },
    development: scenario() !== "production",
    today: today(),
    days: [...days].sort().map(([day, open]) => ({ day, open })),
    outcomes: OUTCOMES,
    keep_reasons: KEEP,
    limits: { photo_bytes: MAX_PHOTO_BYTES, photo_max_side: 4096, photo_min_long_side: 256, retakes_before_keep: 2, dark_below: 40 },
  };
}

export function fieldDay(person: string, day: string | null): Schemas["FieldDay"] {
  const on = day || today();
  const buildings = new Map<string, Schemas["FieldBuilding"]>();
  const jobs = jobsOf(person, on).sort((a, b) => byNumber.compare(`${a.postcode} ${a.street} ${a.house_number}`, `${b.postcode} ${b.street} ${b.house_number}`));
  for (const job of jobs) {
    const { site } = job.document;
    const key = `${site.postcode} ${site.street} ${site.house_number} ${site.addition ?? ""}`;
    const building = buildings.get(key) ?? { location_label: job.location_label, street: site.street, house_number: site.house_number, addition: site.addition ?? null, postcode: site.postcode, town: site.town, jobs: [] };
    building.jobs.push(fieldJob(job, person));
    buildings.set(key, building);
  }
  return { day: on, buildings: [...buildings.values()] };
}

export const fieldSerials = (person: string): Schemas["FieldSerialList"] => ({
  items: jobsOf(person)
    .filter((job) => job.state === "placed" && job.serial)
    .map((job) => ({ job_id: job.id, serial: job.serial ?? "", day: db().assignments[job.id]?.day ?? "" })),
});

/** A job of his: assigned to him, or ended by him. Anything else is unknown. */
const hisJob = (person: string, jobId: string): Job => {
  const job = db().jobs.find((candidate) => candidate.id === jobId);
  const his = job && (job.state === "placed" ? db().assignments[job.id]?.person === person : lastVisit(job.id)?.person === person);
  if (!job || !his) throw world.notFound();
  return job;
};

export function fieldJobDetail(person: string, jobId: string): Schemas["FieldJobDetail"] {
  const job = hisJob(person, jobId);
  const { site } = job.document;
  const visit = openVisit(jobId);
  return {
    ...fieldJob(job, person),
    location_label: job.location_label,
    allowed_outcomes: OUTCOMES.map((outcome) => outcome.code),
    street: site.street,
    house_number: site.house_number,
    addition: site.addition ?? null,
    postcode: site.postcode,
    town: site.town,
    registers: registersOf(job),
    facts: [],
    sharp_threshold: THRESHOLD,
    steps: STEPS,
    photos: visit?.person === person ? db().photos.filter((photo) => photo.visit_id === visit.id).map(publicPhoto) : [],
  };
}

const registersOf = (job: Job) => (job.document.registers?.length ? job.document.registers : [{ code: "1.8.0", unit: "kWh" as const }]);
const publicPhoto = ({ visit_id: _visit, name: _name, ...photo }: PhotoRow): Photo => photo;

export function startVisit(person: string, jobId: string): { visit: Schemas["Visit"]; created: boolean } {
  const job = db().jobs.find((candidate) => candidate.id === jobId);
  if (!job || lastVisit(jobId)?.person !== person) hisJob(person, jobId);
  if (!job) throw world.notFound();
  const open = openVisit(jobId);
  if (open?.person === person) return { visit: publicVisit(open), created: false };
  if (job.state !== "placed") throw new Refusal(409, "wrong-state", "Dieser Auftrag wurde storniert.");
  if (open) throw new Refusal(409, "conflict", "Diesen Auftrag hat gerade jemand anderes begonnen.");
  if (job.not_before && today() < job.not_before.slice(0, 10)) {
    const sentence = `Dieser Auftrag darf erst ab dem ${formatDate(job.not_before)} ausgeführt werden.`;
    throw new Refusal(422, "invalid-input", sentence, [{ field: "/day", code: "before-not-before", sentence }]);
  }
  if (!personEligibility(person, today()).eligible) throw notEligible(person, today(), "Du darfst diesen Auftrag heute nicht ausführen.");
  const row: VisitRow = { id: world.id("vis"), job_id: jobId, attempt: job.failed_visits + 1, state: "open", person, started_at: world.iso(db().now), ended_at: null, captures: null, end: null, replay: null };
  db().visits.push(row);
  world.save();
  return { visit: publicVisit(row), created: true };
}

const publicVisit = (row: VisitRow): Schemas["Visit"] => ({ id: row.id, job_id: row.job_id, attempt: row.attempt, state: row.state, started_at: row.started_at, ended_at: row.ended_at });

/** His visit by id; another's answers as unknown. */
const hisVisit = (person: string, visitId: string): VisitRow => {
  const row = db().visits.find((candidate) => candidate.id === visitId && candidate.person === person);
  if (!row) throw world.notFound();
  return row;
};
const stillOpen = (row: VisitRow) => {
  if (row.state !== "open") throw new Refusal(409, "wrong-state", "Dieser Besuch ist schon beendet.");
};

const photoCaptures = () => STEPS.flatMap((step) => step.captures).filter((capture) => capture.kind === "photo");

/** Take a photo in. The mock measures by the name the file carries: `…unscharf…`, `…dunkel…`, or sharp. */
/** The photo of this capture with these bytes, if the visit holds it already. */
export function heldPhoto(person: string, visitId: string, capture: string, file: Uint8Array): Photo | null {
  const row = hisVisit(person, visitId);
  stillOpen(row);
  const made = digestOf(file);
  const held = db().photos.find((photo) => photo.visit_id === visitId && photo.capture === capture && photo.digest === made);
  return held ? publicPhoto(held) : null;
}

export function upload(person: string, visitId: string, capture: string, file: Uint8Array): Photo {
  const row = hisVisit(person, visitId);
  stillOpen(row);
  if (capture !== "outcome" && !photoCaptures().some((candidate) => candidate.id === capture)) throw new Refusal(422, "invalid-input", "Zu diesem Schritt gehört kein Foto.");
  if (file.length > MAX_PHOTO_BYTES) throw new Refusal(413, "limit", "Das Foto ist zu groß (höchstens 6 MB).");
  if (!isJpeg(file)) throw new Refusal(415, "unsupported-file", "Das ist kein JPEG-Foto.");
  const name = nameIn(file);
  if (name.includes("klein")) throw new Refusal(413, "limit", "Das Foto ist zu klein.");
  if (name.includes("progressiv")) throw new Refusal(415, "unsupported-file", "Das Foto ist ein progressives JPEG. Angenommen werden nur Baseline-JPEGs.");
  const before = db().photos.filter((photo) => photo.visit_id === visitId);
  // A photo sent again after a lost answer is the photo already held.
  const held = before.find((photo) => photo.capture === capture && photo.digest === digestOf(file));
  if (held) return publicPhoto(held);
  if (before.length >= MAX_UPLOADS) throw new Refusal(413, "limit", "Zu diesem Besuch gibt es schon 40 Fotos.");
  const [sharpness, brightness] = name.includes("unscharf") ? [31, 118] : name.includes("dunkel") ? [240, 22] : [412, 131];
  const number = before.filter((photo) => photo.capture === capture).length + 1;
  const made = digestOf(file);
  const sharp = sharpness >= THRESHOLD;
  const photo: PhotoRow = {
    visit_id: visitId,
    name,
    digest: made,
    capture,
    bytes: file.length,
    width: 1600,
    height: 1200,
    sharpness,
    brightness,
    threshold: THRESHOLD,
    sharp,
    upload: number,
    // The same file sent again is no retake: the third different picture may be kept.
    may_keep: !sharp && new Set([...before.filter((photo) => photo.capture === capture).map((photo) => photo.digest), made]).size >= 3,
    created_at: world.iso(db().now),
  };
  db().photos.push(photo);
  world.save();
  return publicPhoto(photo);
}

/** The phone's finish time, held to the start and to five minutes past the clock. */
function finishedAt(row: VisitRow, claim: string | null | undefined): string | null {
  if (!claim) return null;
  const at = Date.parse(claim);
  const refuse = (code: string, sentence: string) => new Refusal(422, "invalid-input", sentence, [{ field: "/finished_at", code, sentence }]);
  if (!/^\d{4}-\d{2}-\d{2}T/.test(claim) || Number.isNaN(at)) throw refuse("not-a-time", "Die Zeit des Abschlusses ist keine gültige Uhrzeit.");
  if (at < Date.parse(row.started_at)) throw refuse("before-start", "Der Besuch kann nicht vor seinem Beginn abgeschlossen sein. Prüf die Uhr des Telefons.");
  if (at > db().now + 5 * 60_000) throw refuse("in-future", "Die Uhr des Telefons geht vor: Der Abschluss liegt in der Zukunft. Stell die Uhr richtig und sende noch einmal.");
  return new Date(at).toISOString().replace(/\.\d{3}Z$/, "Z");
}

/** A stored photo's bytes: the sample of its name, or the first sample for a picture the mock never looked at. */
export const photoBytes = (photoDigest: string, within: (photo: PhotoRow) => boolean): Uint8Array<ArrayBuffer> => {
  const photo = db().photos.find((candidate) => candidate.digest === photoDigest && within(candidate));
  if (!photo) throw world.notFound();
  return samplePhoto(photo.name) ?? samplePhoto("alt-zaehler.jpg") ?? new Uint8Array();
};
export const fieldPhoto = (person: string, visitId: string, photoDigest: string) => {
  stillOpen(hisVisit(person, visitId));
  return photoBytes(photoDigest, (photo) => photo.visit_id === visitId);
};
const jobPhoto = (jobId: string, photoDigest: string) => {
  const visits = db().visits.filter((row) => row.job_id === jobId).map((row) => row.id);
  return photoBytes(photoDigest, (photo) => visits.includes(photo.visit_id));
};
export const deskPhoto = (jobId: string, photoDigest: string) => jobPhoto(world.jobOf(jobId).id, photoDigest);
/** The firm reads a photo as long as it sees the job: until 14 days after its end. */
export const firmPhoto = (jobId: string, photoDigest: string) => jobPhoto(firmJobOf(jobId).id, photoDigest);

// ── The end of a visit ───────────────────────────────────────────────────────

/** The serial a scan is compared by, as the service reads a label's frame. */
function serialOf(scan: string): string {
  const text = scan.trim();
  const lines = text.split("\n").map((line) => line.replace(/\r+$/, ""));
  if (lines.length < 2 || lines[0] !== "{V1" || lines.at(-1) !== "}") return text;
  return lines.slice(1, -1).find((line) => line.startsWith("AA"))?.slice(2).trim() || text;
}

const READING = /^\d{1,12}(\.\d{1,3})?$/;
const german = (value: string) => {
  const [whole = "0", fraction] = value.split(".");
  return `${formatNumber(Number(whole))}${fraction ? `,${fraction}` : ""}`;
};

/** Every unmet item of a submission, in step order, as the faults of `not-complete`. */
function unmet(job: Job, row: VisitRow, captures: Record<string, CaptureInput>): Schemas["Fault"][] {
  const faults: Schemas["Fault"][] = [];
  const fault = (capture: string, code: string, sentence: string, register?: string) =>
    faults.push({ field: `/captures/${capture}${register ? `/values/${register}` : ""}`, code, sentence });
  for (const step of STEPS) {
    for (const capture of step.captures) {
      const given = captures[capture.id];
      const where = `„${capture.label}“ (${step.label})`;
      if (!given || given.kind !== capture.kind) {
        fault(capture.id, "missing", `${where} fehlt.`);
      } else if (given.kind === "scan") {
        if (!given.value.trim()) fault(capture.id, "missing", `${where} fehlt.`);
        else if (capture.expect && job.serial && serialOf(given.value) !== job.serial) {
          fault(capture.id, "mismatch", `${where}: Der Auftrag erwartet ${job.serial}. Gelesen wurde ${serialOf(given.value)}.`);
        }
      } else if (given.kind === "reading") {
        for (const register of registersOf(job)) {
          const value = given.values[register.code];
          if (value === undefined || value === "") fault(capture.id, "missing", `${where}: Der Stand für ${register.code} fehlt.`, register.code);
          else if (!READING.test(value)) fault(capture.id, "not-a-number", `${where}: Der Stand für ${register.code} ist keine Zahl.`, register.code);
        }
      } else if (given.kind === "photo") {
        const photo = db().photos.findLast((candidate) => candidate.digest === given.digest && candidate.visit_id === row.id && candidate.capture === capture.id);
        if (!photo) fault(capture.id, "missing", `${where} fehlt.`);
        // A reason counts only where keeping was allowed; what the request says about sharpness does not exist.
        else if (!photo.sharp && !(given.kept && photo.may_keep)) fault(capture.id, "check-failed", `${where} ist nicht scharf genug.`);
      } else if (given.kind === "choice" && !capture.options?.some((option) => option.id === given.option)) {
        fault(capture.id, "not-an-option", `${where}: Diese Auswahl gibt es nicht.`);
      }
    }
  }
  return faults;
}

const keepLabel = (code: string) => KEEP.find((reason) => reason.code === code)?.label ?? code;
const photoView = (photoDigest: string, kept: { reason: string; note: string | null } | null): Schemas["PhotoView"] | null => {
  const photo = db().photos.find((candidate) => candidate.digest === photoDigest);
  if (!photo) return null;
  const { digest: of, bytes, width, height, sharpness, threshold, sharp } = photo;
  return { digest: of, bytes, width, height, sharpness, threshold, sharp, kept: kept ? { reason: { code: kept.reason, label: keepLabel(kept.reason) }, note: kept.note } : null };
};

function captureViews(job: Job, captures: Record<string, CaptureInput>): Schemas["CaptureView"][] {
  return STEPS.flatMap((step) =>
    step.captures.flatMap((capture): Schemas["CaptureView"][] => {
      const given = captures[capture.id];
      if (!given || capture.kind === "signature") return [];
      return [
        {
          step: step.id,
          step_label: step.label,
          capture: capture.id,
          label: capture.label,
          kind: capture.kind,
          scan: given.kind === "scan" ? { raw: given.value, serial: serialOf(given.value), entered: given.entered, expected: capture.expect ? (job.serial ?? null) : null } : null,
          readings: given.kind === "reading" ? registersOf(job).map((register) => ({ register: register.code, unit: register.unit, value: given.values[register.code] ?? "" })) : null,
          photo: given.kind === "photo" ? photoView(given.digest, given.kept) : null,
          choice: given.kind === "choice" ? { option: given.option, label: capture.options?.find((option) => option.id === given.option)?.label ?? given.option } : null,
        },
      ];
    }),
  );
}

const PARTY: Record<Schemas["PartyCode"], string> = { customer: "Kunde", firm: "Firma", client: "Auftraggeber", nobody: "niemand" };
const party = (code: Schemas["PartyCode"]) => ({ code, label: PARTY[code] });

function disputeView(row: VisitRow): Schemas["VisitDispute"] | null {
  const found = row.dispute;
  if (!found) return null;
  return { state: found.resolved_at ? "resolved" : "open", opened_at: found.opened_at, note: found.note, resolved_at: found.resolved_at, responsible: found.party ? party(found.party) : null };
}

const outcomeOf = (end: Schemas["OutcomeInput"]) => {
  const outcome = OUTCOMES.find((candidate) => candidate.code === end.outcome);
  const reason = outcome?.reasons.find((candidate) => candidate.code === end.reason);
  return { outcome, reason, responsible: reason?.responsible ?? outcome?.responsible ?? { code: "nobody", label: "niemand" } };
};

/** The visits of a job as the coordinator and the firm read them, oldest first. */
export function visitViews(jobId: string): VisitView[] {
  const job = world.jobOf(jobId);
  return db()
    .visits.filter((row) => row.job_id === jobId && row.state !== "abandoned")
    .map((row) => {
      const end = row.end ? outcomeOf(row.end) : null;
      const closed = row.state !== "open";
      const day = berlinDay(Date.parse(row.started_at));
      return {
        id: row.id,
        attempt: row.attempt,
        state: row.state,
        started_at: row.started_at,
        ended_at: row.ended_at,
        finished_at: row.finished_at ?? null,
        firm: FIRM.id,
        firm_name: FIRM.name,
        // Who is at work is the firm's business until the visit is closed.
        person: closed ? { id: row.person, name: personName(row.person) } : null,
        outcome: end?.outcome ? { code: end.outcome.code, label: end.outcome.label } : null,
        reason: end?.reason ? { code: end.reason.code, label: end.reason.label } : null,
        // The effective party: the resolved one, else the original.
        responsible: row.dispute?.party ? party(row.dispute.party) : end ? end.responsible : null,
        dispute: disputeView(row),
        on_statement: row.state === "failed" && money.onStatement(row.id),
        note: row.end?.note ?? null,
        outcome_photo: row.end?.photo ? photoView(row.end.photo, null) : null,
        captures: row.state === "submitted" && row.captures ? captureViews(job, row.captures) : [],
        eligibility: closed ? { firm: { catalog: CATALOG_VERSION, job: "zaehlerwechsel", on: day, eligible: true, reasons: [], from: null }, person: personEligibility(row.person, day) } : null,
      };
    });
}

export const resultRef = (jobId: string): Schemas["ResultRef"] | null => {
  const result = db().results[jobId];
  return result ? { shape: "device-change.v1", digest: result.digest, href: `${location.origin}/api/v1/jobs/${jobId}/result`, created_at: result.created_at } : null;
};

export function result(jobId: string): Record<string, unknown> {
  world.jobOf(jobId);
  const stored = db().results[jobId];
  if (!stored) throw new Refusal(404, "not-found", "Für diesen Auftrag gibt es noch kein Ergebnis.");
  return stored.document;
}

export const flagsOf = (jobId: string): Schemas["Flag"][] =>
  db()
    .flags.filter((flag) => flag.job_id === jobId && flag.kind !== "firm-link-not-sent")
    .map((flag) => ({ id: flag.id, kind: flag.kind as Schemas["Flag"]["kind"], sentence: money.flagSentence(flag), created_at: flag.created_at, seen_at: flag.seen_at }));

/** „Gesehen": once; a second call changes nothing. */
export function seen(jobId: string, flagId: string) {
  const job = world.jobOf(jobId);
  const flag = db().flags.find((candidate) => candidate.id === flagId && candidate.job_id === jobId);
  if (!flag) throw world.notFound();
  if (!flag.seen_at) {
    flag.seen_at = world.iso(db().now);
    record(job, job.state, "flag-seen", "Hinweis gesehen");
    world.save();
  }
}

const failedRow = (visitId: string) => {
  const row = db().visits.find((candidate) => candidate.id === visitId);
  if (!row) throw world.notFound();
  if (row.state !== "failed") throw new Refusal(409, "wrong-state", "Widersprechen geht nur gegen einen erfolglosen Besuch.");
  return row;
};

/** The visit's `visit.failed` again, as the latest one went out, with what changed. */
function failedAgain(job: Job, row: VisitRow, change: (data: Record<string, unknown>) => Record<string, unknown>) {
  const last = db().events.findLast((event) => event.type === "de.fieldlink.visit.failed" && event.data.visit_id === row.id);
  if (last) world.event("visit.failed", job.reference, change({ ...last.data }), job);
}

/** The customer disputes a failed visit; an open dispute is answered as it is. */
export function dispute(visitId: string, input: Schemas["DisputeInput"]): { created: boolean; dispute: Schemas["VisitDispute"] } {
  const note = input.note?.trim() || null;
  if (note && note.length > 500) throw new Refusal(422, "invalid-input", "Die Notiz hat 1 bis 500 Zeichen und keine Steuerzeichen.", [{ field: "/note", code: "note-invalid", sentence: "Die Notiz hat 1 bis 500 Zeichen und keine Steuerzeichen." }]);
  const row = failedRow(visitId);
  const open = disputeView(row);
  if (open?.state === "open") return { created: false, dispute: open };
  if (money.onStatement(row.id)) {
    const sentence = "Der Besuch steht schon auf einer Abrechnung. Bitte der Zeile der Abrechnung widersprechen.";
    throw new Refusal(409, "wrong-state", sentence, [{ field: "/visit", code: "on-statement", sentence }]);
  }
  const job = world.jobOf(row.job_id);
  row.dispute = { opened_at: world.iso(db().now), note, resolved_at: null, party: null };
  record(job, job.state, "disputed", "Widerspruch zum erfolglosen Besuch erfasst");
  failedAgain(job, row, (data) => ({ ...data, disputed: true }));
  world.save();
  return { created: true, dispute: disputeView(row) as Schemas["VisitDispute"] };
}

/** The open dispute resolved, naming whose side the visit fell on. */
export function resolve(visitId: string, input: Schemas["ResolutionInput"]): Schemas["VisitDispute"] {
  const row = failedRow(visitId);
  if (!row.dispute || row.dispute.resolved_at) throw new Refusal(409, "wrong-state", "Zu diesem Besuch ist kein Widerspruch offen.");
  if (!(input.responsible in PARTY)) throw new Refusal(422, "invalid-input", "Bitte angeben, wer verantwortlich ist.", [{ field: "/responsible", code: "unknown", sentence: "Bitte angeben, wer verantwortlich ist." }]);
  const job = world.jobOf(row.job_id);
  Object.assign(row.dispute, { resolved_at: world.iso(db().now), party: input.responsible });
  record(job, job.state, "resolved", "Widerspruch geklärt");
  failedAgain(job, row, ({ disputed: _, ...data }) => ({ ...data, responsible: party(input.responsible) }));
  world.save();
  return disputeView(row) as Schemas["VisitDispute"];
}

function failedVisits(jobId: string) {
  return db()
    .visits.filter((row) => row.job_id === jobId && row.state === "failed" && row.end)
    .map((row) => {
      const end = outcomeOf(row.end as Schemas["OutcomeInput"]);
      return {
        attempt: row.attempt,
        ended_at: row.ended_at,
        outcome: { code: end.outcome?.code, label: end.outcome?.label },
        reason: end.reason ? { code: end.reason.code, label: end.reason.label } : null,
        responsible: end.responsible,
        photo: row.end?.photo ?? null,
        note: row.end?.note ?? null,
      };
    });
}

function storeResult(job: Job, visitId: string, document: Record<string, unknown>) {
  db().results[job.id] = { document, digest: digest(), created_at: world.iso(db().now) };
  money.onResult(job, visitId, db().results[job.id]?.digest ?? "", world.iso(db().now), document);
  return { shape: "device-change.v1", href: `${location.origin}/api/v1/jobs/${job.id}/result`, digest: db().results[job.id]?.digest };
}

const jobPart = (job: Job) => ({ id: job.id, reference: job.reference, assets: job.document.assets ?? [], type: job.job_type, catalog_version: job.catalog_version });

/** The next open job of the same building for the same Monteur. */
function nextInBuilding(job: Job, person: string): string | null {
  const { site } = job.document;
  const same = (other: Job) => other.document.site.street === site.street && other.document.site.house_number === site.house_number && (other.document.site.addition ?? "") === (site.addition ?? "") && other.postcode === job.postcode;
  return jobsOf(person).find((other) => other.id !== job.id && other.state === "placed" && same(other))?.id ?? null;
}

export function submit(person: string, visitId: string, body: Schemas["SubmitVisit"]): Schemas["VisitEnded"] {
  const row = hisVisit(person, visitId);
  const sent = JSON.stringify(body);
  if (row.replay) {
    if (row.replay.body === sent) return row.replay.answer;
    throw new Refusal(409, "wrong-state", "Dieser Besuch ist schon beendet.");
  }
  stillOpen(row);
  const job = world.jobOf(row.job_id);
  // „Darf er?" is decided for the day the visit began, whenever the phone sends it.
  const began = berlinDay(Date.parse(row.started_at));
  if (!personEligibility(person, began).eligible) throw notEligible(person, began, "Du darfst diesen Auftrag heute nicht ausführen.");
  const finished = finishedAt(row, body.finished_at);
  const faults = unmet(job, row, body.captures);
  if (faults.length > 0) throw new Refusal(422, "not-complete", "Der Nachweis ist noch nicht vollständig.", faults);

  const ended = world.iso(db().now);
  Object.assign(row, { state: "submitted", ended_at: ended, finished_at: finished, captures: body.captures });
  const views = captureViews(job, body.captures);
  const kept = views.filter((view) => view.photo?.kept);
  const device = (serial: string, readings: string, photo: string) => {
    const scan = views.find((view) => view.capture === serial)?.scan;
    const picture = views.find((view) => view.capture === photo)?.photo;
    return {
      serial: scan?.serial,
      scan: { raw: scan?.raw, entered: scan?.entered },
      readings: views.find((view) => view.capture === readings)?.readings ?? [],
      photo: picture
        ? { capture: photo, digest: picture.digest, sharpness: picture.sharpness, threshold: picture.threshold, sharp: picture.sharp, kept: picture.kept ? { code: picture.kept.reason.code, label: picture.kept.reason.label, note: picture.kept.note } : null }
        : null,
    };
  };
  const seals = views.find((view) => view.capture === "marks")?.choice ?? null;
  const reference = storeResult(job, row.id, {
    shape: "device-change.v1",
    outcome: "done",
    job: jobPart(job),
    visit: { id: row.id, attempt: row.attempt, started_at: row.started_at, ended_at: ended, firm: { id: FIRM.id, name: FIRM.name }, person: { id: person } },
    old_device: device("old-serial", "old-reading", "old-photo"),
    new_device: device("new-serial", "new-reading", "new-photo"),
    seals,
    marks: kept.map((view) => ({ code: "photo-kept", label: "Foto mit Begründung behalten", capture: view.capture })),
    failed_visits: failedVisits(job.id),
  });
  record(job, "submitted", "submitted", "Eingereicht");
  money.onSubmitted(job, row.id, ended);
  delete db().assignments[job.id];
  for (const view of kept) {
    const reason = view.photo?.kept?.note ? `${view.photo.kept.reason.label}: ${view.photo.kept.note}` : (view.photo?.kept?.reason.label ?? "");
    db().flags.push({ id: world.id("flag"), kind: "photo-kept", job_id: job.id, firm: null, reason, sentence: `Ein Foto wurde mit Begründung behalten: ${reason}.`, created_at: ended, seen_at: null });
  }
  world.event(
    "job.submitted",
    job.reference,
    { job_id: job.id, visit_id: row.id, attempt: row.attempt, firm: FIRM.id, firm_name: FIRM.name, result: reference, started_at: row.started_at, ended_at: ended, held: kept.length > 0, marks: kept.map(() => ({ code: "photo-kept", label: "Foto mit Begründung behalten" })) },
    job,
  );
  // Photos a retake replaced go with the end of the visit.
  const named = new Set(Object.values(body.captures).flatMap((capture) => (capture.kind === "photo" ? [capture.digest] : [])));
  db().photos = db().photos.filter((photo) => photo.visit_id !== row.id || named.has(photo.digest));

  const reading = (capture: string) => (views.find((view) => view.capture === capture)?.readings ?? []).map((line) => ({ label: line.register, value: `${german(line.value)} ${line.unit}` }));
  const answer: Schemas["VisitEnded"] = {
    visit: publicVisit(row),
    job: fieldJob(job, person),
    summary: {
      title: "Erledigt.",
      recipient: AUFTRAGGEBER.name,
      lines: [
        { label: "Alter Zähler", value: views.find((view) => view.capture === "old-serial")?.scan?.serial ?? "" },
        ...reading("old-reading"),
        { label: "Neuer Zähler", value: views.find((view) => view.capture === "new-serial")?.scan?.serial ?? "" },
        ...reading("new-reading"),
        ...(seals ? [{ label: "Plomben", value: seals.label }] : []),
        { label: "Fotos", value: String(views.filter((view) => view.photo).length) },
      ],
      held: kept.length > 0,
      next_job_id: nextInBuilding(job, person),
    },
  };
  row.replay = { body: sent, answer };
  world.save();
  return answer;
}

export function outcome(person: string, visitId: string, body: Schemas["OutcomeInput"]): Schemas["VisitEnded"] {
  const row = hisVisit(person, visitId);
  const sent = JSON.stringify(body);
  if (row.replay) {
    if (row.replay.body === sent) return row.replay.answer;
    throw new Refusal(409, "wrong-state", "Dieser Besuch ist schon beendet.");
  }
  stillOpen(row);
  const job = world.jobOf(row.job_id);
  const { outcome: chosen, reason, responsible } = outcomeOf(body);
  const finished = finishedAt(row, body.finished_at);
  const faults: Schemas["Fault"][] = [];
  const note = body.note?.trim() || null;
  if (!chosen) faults.push({ field: "/outcome", code: "missing", sentence: "Bitte wählen, was los ist." });
  else {
    if (chosen.reasons.length > 0 && !body.reason) faults.push({ field: "/reason", code: "missing", sentence: "Bitte einen Grund wählen." });
    else if (body.reason && !reason) faults.push({ field: "/reason", code: "not-a-reason", sentence: "Diesen Grund gibt es hier nicht." });
    if (reason?.needs_note && !note) faults.push({ field: "/note", code: "missing", sentence: "Bitte kurz schreiben, was los ist." });
    if (note && note.length > 500) faults.push({ field: "/note", code: "too-long", sentence: "Die Notiz ist zu lang (höchstens 500 Zeichen)." });
    const photo = body.photo ? db().photos.findLast((candidate) => candidate.digest === body.photo && candidate.visit_id === row.id && candidate.capture === "outcome") : null;
    if (chosen.photo === "required" && !photo) faults.push({ field: "/photo", code: "missing", sentence: "Hierzu gehört ein Foto." });
  }
  if (faults.length > 0 || !chosen) throw new Refusal(422, "invalid-input", "So lässt sich der Besuch nicht beenden.", faults);

  const ended = world.iso(db().now);
  const end = { ...body, note };
  Object.assign(row, { state: "failed", ended_at: ended, finished_at: finished, end });
  job.failed_visits += 1;
  const final = chosen.ends_job || money.roundFailed(job) >= job.attempts_allowed;
  const visitLabel = `Besuch ${row.attempt} gescheitert: ${chosen.label}`;
  record(job, job.state, "visit-failed", visitLabel);
  world.event(
    "visit.failed",
    job.reference,
    { job_id: job.id, visit_id: row.id, attempt: row.attempt, attempts_allowed: job.attempts_allowed, firm: FIRM.id, firm_name: FIRM.name, outcome: { code: chosen.code, label: chosen.label }, reason: reason ? { code: reason.code, label: reason.label } : null, responsible, photo: Boolean(body.photo), final, ended_at: ended },
    job,
  );
  db().photos = db().photos.filter((photo) => photo.visit_id !== row.id || photo.digest === body.photo);
  if (final) {
    const reference = storeResult(job, row.id, { shape: "device-change.v1", outcome: "failed", job: jobPart(job), visit: null, old_device: null, new_device: null, seals: null, marks: [], failed_visits: failedVisits(job.id) });
    record(job, "failed", "failed", "Gescheitert");
    delete db().assignments[job.id];
    db().flags.push({ id: world.id("flag"), kind: "job-failed", job_id: job.id, firm: null, reason: chosen.label, sentence: `Der Auftrag ist gescheitert: ${chosen.label}.`, created_at: ended, seen_at: null });
    world.event("job.failed", job.reference, { job_id: job.id, failed_visits: job.failed_visits, outcome: { code: chosen.code, label: chosen.label }, responsible, result: reference }, job);
  }
  const answer: Schemas["VisitEnded"] = {
    visit: publicVisit(row),
    job: fieldJob(job, person),
    summary: {
      title: "Besuch beendet.",
      recipient: AUFTRAGGEBER.name,
      lines: [
        { label: chosen.label, value: reason?.label ?? "" },
        { label: "Verantwortlich", value: responsible.label },
      ],
      held: false,
      next_job_id: nextInBuilding(job, person),
    },
  };
  row.replay = { body: sent, answer };
  world.save();
  return answer;
}

/** „Doch nicht begonnen": the visit counts for nothing and its photos go. */
export function abandon(person: string, visitId: string): Schemas["VisitAbandoned"] {
  const row = hisVisit(person, visitId);
  stillOpen(row);
  const job = world.jobOf(row.job_id);
  endAsNotBegun(row);
  world.save();
  return { job: fieldJob(job, person) };
}

// ── What Eingang shows of all this ───────────────────────────────────────────

export function inboxItems(): C.InboxItem[] {
  return db()
    .flags.filter((flag) => !flag.seen_at)
    .flatMap((flag): C.InboxItem[] => {
      const added = money.inboxItem(flag);
      if (added !== undefined) return added ? [added] : [];
      if (flag.kind === "firm-link-not-sent") {
        return [{
          kind: "firm-link-not-sent",
          title: `Link an ${FIRM.name} nicht zugestellt`,
          reason: "Die E-Mail mit dem Arbeitsbereich-Link konnte nicht gesendet werden.",
          since: flag.created_at,
          count: 1,
          action: { label: "Erneut senden", kind: "send-firm-link" },
          ...NO_TARGET,
          firm: FIRM.id,
          firm_name: FIRM.name,
          statement_id: null,
        }];
      }
      const job = world.jobOf(flag.job_id ?? "");
      const title = `${job.reference} · ${job.street} ${job.house_number}`;
      const failed = lastVisit(job.id);
      const end = failed?.end ? outcomeOf(failed.end) : null;
      return [{
        kind: flag.kind as C.InboxKind,
        title,
        reason:
          flag.kind === "photo-kept"
            ? `Foto mit Begründung behalten: ${flag.reason}.`
            : `Gescheitert nach ${job.failed_visits === 1 ? "1 Besuch" : `${job.failed_visits} Besuchen`}: ${flag.reason}. Verantwortlich: ${end?.responsible.label ?? "niemand"}.`,
        since: flag.created_at,
        count: 1,
        action: { label: "Ansehen", kind: "show-job" },
        ...NO_TARGET,
        job_id: job.id,
        flag_id: flag.id,
        statement_id: null,
      }];
    });
}

// ── Development mode ─────────────────────────────────────────────────────────

/** A fresh key for a person, as development mode hands one out. */
export function devMonteurKey(person: string): string {
  knownPerson(person);
  const key = linkKey("flm_");
  db().people[person] = { key, state: "active", expires_at: world.iso(db().now + 30 * DAY), created_at: world.iso(db().now) };
  world.save();
  return key;
}

const SAMPLES: Schemas["SamplePhoto"][] = [
  { name: "alt-zaehler.jpg", label: "Alter Zähler", for: "old", blurred: false, bytes: 0 },
  { name: "neu-zaehler.jpg", label: "Neuer Zähler", for: "new", blurred: false, bytes: 0 },
  { name: "neu-zaehler-unscharf.jpg", label: "Neuer Zähler, verwackelt", for: "new", blurred: true, bytes: 0 },
  { name: "neu-zaehler-dunkel.jpg", label: "Neuer Zähler, zu dunkel", for: "new", blurred: false, bytes: 0 },
  { name: "tuer.jpg", label: "Verschlossene Tür", for: "door", blurred: false, bytes: 0 },
  { name: "schrank.jpg", label: "Zählerschrank", for: "any", blurred: false, bytes: 0 },
];
export const samplePhotos = (): Schemas["SamplePhotoList"] => ({ items: SAMPLES.map((sample) => ({ ...sample, bytes: samplePhoto(sample.name)?.length ?? 0 })) });

export function sampleScan(jobId: string): Schemas["SampleScan"] {
  const serial = world.jobOf(jobId).serial ?? "";
  return { typed: serial, label: `{V1\r\nAA${serial}\r\nAB2024\r\n}` };
}
