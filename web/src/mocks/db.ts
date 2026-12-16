// The mock's stand-in for the service: the sample list of Stadtwerke Musterstadt
// and the road a job takes, in memory. The state is mirrored to localStorage so
// a reload or a second tab (the firm opening its link) sees the same world.
//
// `localStorage["fieldlink.mock.scenario"]` bends the world:
// - `"not-eligible"` ends the firm's register entry before the Paket's last due day
// - `"production"` takes development mode away, so the token must be entered
// - `"revoked-link"` refuses every link key, as after the office revoked it
// - `"offline"` lets every request fail as a lost connection does
// A subscription address is refused by the service's rule, with no scenario.
import type * as C from "../api/contract";
import type { Schemas } from "../api/lite";
import { formatDate, formatMoney, formatPostcodes, formatWeekday } from "../i18n/format";
import * as hooks from "./hooks";
import * as household from "./household";
import * as money from "./money";
import * as visit from "./visit";

/** A job as the mock stores it; what a visit adds is computed when it is read. */
export type Job = Omit<C.Job, "visits" | "result" | "flags" | "visit_open" | "accept_by" | "marked" | "notice" | "notices" | "acceptance" | "objections" | "marks" | "returns" | "results" | "money" | "working_days_left" | "policy"> & {
  /** The Ersatztermin the job was announced with, and whether its household took it. */
  alternative_id?: string | null;
  took_alternative?: boolean;
  /** The Auftraggeber agrees this job's window itself (policy `client`). */
  client_owned?: boolean;
  // The mock imports the meter sample. The real-service browser lane also imports site-reference jobs.
  street: string; house_number: string; postcode: string; town: string; customer_name: string;
  document: C.Job["document"] & { site: Schemas["Site"]; customer: Schemas["Customer"] };
};
type Package = Schemas["Package"];
type Field = Schemas["Field"];
type Mapping = Schemas["MappingChoices"];
type Arrival = { view: Schemas["ArrivalView"]; committed: boolean };
type Mail = Schemas["Mail"];

export type Db = {
  now: number;
  ids: number;
  arrivals: Record<string, Arrival>;
  remembered: Mapping | null;
  jobs: Job[];
  packages: Package[];
  offers: Record<string, string>;
  mail: Mail[];
  events: Schemas["Event"][];
} & visit.State &
  hooks.State &
  money.State &
  household.State;

export const AUFTRAGGEBER = { id: "stadtwerke-musterstadt", name: "Stadtwerke Musterstadt" };
export const TOKEN = "dev-coordinator-0123456789abcdef0123456789abcdef";
export const FIRM = { id: "elektro-meier", name: "Elektro Meier GmbH", lot: "musterstadt-mitte" };
/** The coordinator the sign-in proxy names. */
export const OPERATOR = { id: "maria.hoffmann", name: "Maria Hoffmann" };
const JOB_TYPE = { id: "zaehlerwechsel", name: "Zählerwechsel" };
const START = Date.parse("2026-11-19T08:00:00+01:00");
const STORE = "fieldlink.mock";
// An identifier of the schema, never fetched.
const EVENT_SCHEMA = "https://fieldlink.dev/schemas/events/v1/";
/** The visit facts the service publishes as `appointment@1`. */
const APPOINTMENT_TYPES = new Set(["visit.failed", "visit.scheduled", "visit.cancelled", "job.submitted"]);
const JOB_LABEL: Record<Job["state"], string> = {
  created: "Angelegt",
  offered: "Abgerufen",
  placed: "Vergeben",
  unplaced: "Offen",
  cancelled: "Storniert",
  submitted: "Eingereicht",
  failed: "Gescheitert",
  accepted: "Abgenommen",
  settled: "Abgerechnet",
};
const PACKAGE_LABEL: Record<Package["state"], string> = { proposed: "Vorgeschlagen", offered: "Abgerufen", taken: "Angenommen", unplaced: "Offen" };
const setJob = (job: Job, state: Job["state"]) => Object.assign(job, { state, state_label: JOB_LABEL[state] });
const setPackage = (pkg: Package, state: Package["state"]) => Object.assign(pkg, { state, state_label: PACKAGE_LABEL[state] });

const fresh = (): Db => ({ now: START, ids: 0, arrivals: {}, remembered: null, jobs: [], packages: [], offers: {}, mail: [], events: [], ...visit.fresh(), ...hooks.fresh(), ...money.fresh(), ...household.fresh() });

const store = (): Storage | null => {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
};

function load(): Db {
  try {
    const saved = store()?.getItem(STORE);
    if (saved) return { ...fresh(), ...(JSON.parse(saved) as Db) };
  } catch {
    /* a broken mirror starts the world again */
  }
  return fresh();
}

let db = load();
const save = () => {
  try {
    store()?.setItem(STORE, JSON.stringify(db));
  } catch {
    /* the mirror is a convenience */
  }
};

export function reset() {
  db = fresh();
  save();
}

/** A refusal the handlers turn into `application/problem+json`. */
export class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly code: Schemas["ProblemCode"],
    readonly detail: string,
    readonly faults?: Schemas["Fault"][],
    /** Further members of the problem document (`from`, `started_at`). */
    readonly extra?: Record<string, unknown>,
  ) {
    super(detail);
  }
}
const notFound = () => new Refusal(404, "not-found", "Das gibt es nicht.");

const iso = (ms: number) => new Date(ms).toISOString();
const id = (prefix: string) => `${prefix}-${String((db.ids += 1)).padStart(4, "0")}`;
const event = (type: string, subject: string, data: Record<string, unknown>, job?: Job) => {
  // The count of a job's events is its `sequence`; a visit's events have no history entry of their own.
  if (job) db.sequences[job.id] = (db.sequences[job.id] ?? 0) + 1;
  db.events.push({
    specversion: "1.0",
    id: id("evt"),
    source: "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt",
    type: `de.fieldlink.${type}`,
    time: iso(db.now),
    subject,
    datacontenttype: "application/json",
    dataschema: APPOINTMENT_TYPES.has(type) ? "urn:open-utility-stack:appointment:1" : `${EVENT_SCHEMA}de.fieldlink.${type}.json`,
    dataclassification: "confidential",
    authtype: "system",
    correlationid: `00000000-0000-7000-8000-${String(db.ids).padStart(12, "0")}`,
    ...(type.startsWith("package.") ? {} : { dataregulation: "GDPR", datacategory: "standard" }),
    partitionkey: subject,
    ...(job ? { sequence: String(db.sequences[job.id]).padStart(10, "0") } : {}),
    data: job ? { ...data, client_reference: subject } : data,
  });
  hooks.enqueue(db.events.length);
};

// ── The sample list ──────────────────────────────────────────────────────────

const HEADERS = ["Auftragsnummer", "Straße", "Hausnummer", "PLZ", "Ort", "Kunde", "Zählernummer", "Zählwerke", "Fällig bis"] as const;
const PROPOSED: Field[] = ["reference", "street", "house_number", "postcode", "town", "customer", "serial", "registers", "due"];
const REQUIRED: Field[] = ["reference", "postcode", "town", "customer", "due"];
const FIELD_LABEL: Partial<Record<Field, string>> = { reference: "Auftragsnummer", postcode: "PLZ", town: "Ort", customer: "Kunde", due: "Fällig bis", street: "Straße", house_number: "Hausnummer" };

const STREETS: [postcode: string, street: string, count: number][] = [
  ["48143", "Am Markt", 5],
  ["48143", "Hauptstraße", 8],
  ["48143", "Lindenweg", 2],
  ["48143", "Rosenstraße", 1],
  ["48145", "Bahnhofstraße", 5],
  ["48145", "Gartenstraße", 3],
  ["48145", "Schulstraße", 1],
  ["48147", "Friedrich-Wilhelm-Weber-Straße", 2],
  ["48147", "Schillerstraße", 2],
  ["48147", "Wiesengrund", 1],
  ["48149", "Kirchplatz", 2],
  ["48149", "Mühlenweg", 2],
  ["48149", "Nordring", 1],
  ["48149", "Zum Alten Wasserwerk", 1],
];
const NAMES = [
  "Müller", "Schmidt", "Schneider", "Fischer", "Weber", "Meyer", "Wagner", "Becker", "Schulz", "Hoffmann",
  "Schäfer", "Koch", "Bauer", "Richter", "Klein", "Wolf", "Schröder", "Neumann", "Schwarz", "Zimmermann",
  "Braun", "Krüger", "Hofmann", "Hartmann", "Lange", "Schmitt", "Werner", "Krause", "Lehmann", "Schulze",
  "Köhler", "Herrmann", "König", "Walter", "Mayer", "Huber", "Kaiser", "Fuchs", "Peters", "Lang",
];

type SheetRow = { number: number; cells: string[] };

/** Forty rows: 36 in the firm's lot, one in 48231, and rows 12, 23 and 31 with a fault each. */
function sampleRows(): SheetRow[] {
  const valid: string[][] = [];
  for (const [postcode, street, count] of STREETS) {
    for (let n = 0; n < count; n += 1) valid.push([street, String(3 + n * 2), postcode]);
  }
  valid.splice(20, 0, ["Dorfstraße", "4", "48231"]);
  const faulty: Record<number, string[]> = { 12: ["Hauptstraße", "21", "4814"], 23: ["Bahnhofstraße", "17", "48145"], 31: ["Kirchplatz", "9", "48149"] };
  const rows: SheetRow[] = [];
  let hauptstrasse = 0;
  for (let number = 2; number <= 41; number += 1) {
    const site = faulty[number] ?? valid.shift();
    if (!site) break;
    const index = number - 2;
    const [street = "", plain = "", postcode = ""] = site;
    // One building with four meters: the first four rows of Hauptstraße share number 12, the fifth is 12 a.
    const inStreet = street === "Hauptstraße" && postcode === "48143" ? (hauptstrasse += 1) : 0;
    const house = inStreet >= 1 && inStreet <= 5 ? "12" : plain;
    const lettered = inStreet === 5 || (inStreet === 0 && index % 9 === 4);
    rows.push({
      number,
      cells: [
        number === 31 ? "" : `PM-${4711 + index}`,
        street,
        lettered ? `${house} a` : house,
        postcode,
        "Musterstadt",
        `${"ABCDEFGHIJKLMNOPRSTUW"[index % 21]}. ${NAMES[index]}`,
        `1ESY11601234${String(56 + index).padStart(2, "0")}`,
        inStreet === 2 ? "1.8.1 1.8.2" : "1.8.0",
        number === 23 ? "31.02.2027" : index % 4 === 3 ? "15.01.2027" : "31.01.2027",
      ],
    });
  }
  return rows;
}

export const sampleCsv = (): string =>
  [HEADERS.join(";"), ...sampleRows().map((row) => row.cells.join(";"))].join("\r\n") + "\r\n";

const missingRequired = (mapping: Mapping): Field[] => {
  const mapped = new Set(Object.values(mapping));
  const missing = REQUIRED.filter((field) => !mapped.has(field));
  if (!mapped.has("street_and_number") && !(mapped.has("street") && mapped.has("house_number"))) {
    missing.push(...(["street", "house_number"] as const).filter((field) => !mapped.has(field)));
  }
  return missing;
};

export function upload(fileName: string): Schemas["ArrivalView"] {
  if (!/\.(csv|txt|xlsx)$/i.test(fileName)) {
    throw new Refusal(415, "unsupported-file", "Diese Datei ist keine Tabelle. Es gehen CSV aus Excel und XLSX.");
  }
  const rows = sampleRows();
  const mapping: Mapping = db.remembered ?? Object.fromEntries(PROPOSED.map((field, index) => [String(index), field]));
  const view: Schemas["ArrivalView"] = {
    id: id("arr"),
    source: "sheet",
    file_name: fileName,
    rows: rows.length,
    headers: HEADERS.map((header, index) => ({ index, header, sample: rows.slice(0, 3).map((row) => row.cells[index] ?? "") })),
    mapping,
    mapping_remembered: db.remembered !== null,
    job_type: JOB_TYPE.id,
    job_types: [JOB_TYPE],
    missing_required: missingRequired(mapping),
    state: "open",
  };
  db.arrivals[view.id] = { view, committed: false };
  save();
  return view;
}

const arrivalOf = (arrivalId: string): Arrival => {
  const arrival = db.arrivals[arrivalId];
  if (!arrival) throw notFound();
  return arrival;
};

export const arrival = (arrivalId: string) => arrivalOf(arrivalId).view;

export function map(arrivalId: string, mapping: Mapping): Schemas["ArrivalView"] {
  const found = arrivalOf(arrivalId);
  found.view = { ...found.view, mapping, mapping_remembered: false, missing_required: missingRequired(mapping) };
  db.remembered = mapping;
  save();
  return found.view;
}

type Checked = { row: SheetRow; result: Schemas["RowResult"]; job?: Job };

const germanDate = (value: string): string | null => {
  const match = /^(\d{1,2})\.(\d{1,2})\.(\d{2,4})$/.exec(value);
  if (!match) return null;
  const [day, month, year] = [Number(match[1]), Number(match[2]), Number(match[3]) < 100 ? 2000 + Number(match[3]) : Number(match[3])];
  const date = new Date(Date.UTC(year, month - 1, day));
  if (date.getUTCMonth() !== month - 1 || date.getUTCDate() !== day) return null;
  return date.toISOString().slice(0, 10);
};

function checkRows(found: Arrival): Checked[] {
  const { mapping } = found.view;
  const missing = found.view.missing_required[0];
  if (missing) throw new Refusal(422, "invalid-input", `Für ‚${FIELD_LABEL[missing] ?? missing}‘ fehlt noch eine Spalte.`);
  const column = (field: Field) => Number(Object.keys(mapping).find((index) => mapping[index] === field) ?? -1);
  return sampleRows().map((row) => {
    const cell = (field: Field) => row.cells[column(field)]?.trim() ?? "";
    const fault = (field: string, source: Field, code: string, sentence: string) => ({
      field,
      column: column(source),
      header: HEADERS[column(source)] ?? "",
      value: cell(source).slice(0, 60),
      code,
      sentence,
    });
    const faults: Schemas["RowFault"][] = [];
    const reference = cell("reference");
    if (!reference) faults.push(fault("/reference", "reference", "missing", "Die Auftragsnummer fehlt."));
    if (!/^\d{5}$/.test(cell("postcode"))) faults.push(fault("/site/postcode", "postcode", "invalid-postcode", "Die Postleitzahl hat fünf Ziffern."));
    const due = germanDate(cell("due"));
    if (!due) faults.push(fault("/due", "due", "invalid-date", "Dieses Datum gibt es nicht."));
    if (faults.length > 0 || !due) return { row, result: { row: row.number, ...(reference ? { reference } : {}), outcome: "refused", covered: false, faults } };

    const postcode = cell("postcode");
    const covered = postcode >= "48143" && postcode <= "48149";
    const [house = "", addition] = cell("house_number").split(" ");
    const existing = db.jobs.some((job) => job.reference === reference);
    const job: Job = {
      id: "",
      erased_at: null,
      reference,
      job_type: JOB_TYPE.id,
      job_type_name: JOB_TYPE.name,
      agreed: null,
      work_order: null,
      day_request: null,
      household_link_at: null,
      state: "created",
      state_label: JOB_LABEL.created,
      street: cell("street"),
      house_number: addition ? `${house} ${addition}` : house,
      postcode,
      town: cell("town"),
      location_label: null,
      customer_name: cell("customer"),
      serial: cell("serial") || null,
      due,
      firm: covered ? FIRM.id : null,
      firm_name: covered ? FIRM.name : null,
      package_id: null,
      covered,
      document: {
        type: JOB_TYPE.id,
        reference,
        due,
        site: { street: cell("street"), house_number: house, ...(addition ? { addition } : {}), postcode, town: cell("town") },
        customer: { name: cell("customer") },
        ...(cell("serial") ? { device: { serial: cell("serial") } } : {}),
        registers: cell("registers").split(/\s+/).filter(Boolean).map((code) => ({ code, unit: "kWh" as const })),
      },
      catalog_version: visit.CATALOG_VERSION,
      not_before: null,
      created_at: iso(db.now),
      history: [],
      failed_visits: 0,
      attempts_allowed: visit.ATTEMPTS,
    };
    return {
      row,
      job,
      result: {
        row: row.number,
        reference,
        outcome: existing ? "existing" : "ready",
        covered,
        faults: [],
      },
    };
  });
}

function summarise(checked: Checked[]): Schemas["ArrivalResult"]["summary"] {
  const count = (outcome: Schemas["Outcome"]) => checked.filter((entry) => entry.result.outcome === outcome).length;
  return {
    ready: count("ready"),
    created: count("created"),
    existing: count("existing"),
    conflict: count("conflict"),
    refused: count("refused"),
    uncovered: checked.filter((entry) => !entry.result.covered && (entry.result.outcome === "ready" || entry.result.outcome === "created")).length,
  };
}

const attention = (checked: Checked[]) => checked.map((entry) => entry.result).filter((result) => result.outcome !== "ready" && result.outcome !== "created");

function uncoveredPostcodes(checked: Checked[]): Schemas["UncoveredPostcode"][] {
  const counts = new Map<string, number>();
  for (const { job, result } of checked) {
    if (job && !result.covered && (result.outcome === "ready" || result.outcome === "created")) counts.set(job.postcode, (counts.get(job.postcode) ?? 0) + 1);
  }
  return [...counts].sort().map(([postcode, count]) => ({ postcode, count, sentence: `Kein Rahmenvertrag deckt ${postcode} ab.` }));
}

export function check(arrivalId: string): Schemas["ArrivalResult"] {
  const checked = checkRows(arrivalOf(arrivalId));
  return { arrival_id: arrivalId, dry_run: true, summary: summarise(checked), rows: attention(checked), uncovered: uncoveredPostcodes(checked) };
}

export const scenario = () => store()?.getItem("fieldlink.mock.scenario") ?? null;

export const eligibility = (): Schemas["Eligibility"] => {
  const refused = scenario() === "not-eligible";
  return {
    catalog: "2026.11.1",
    job: JOB_TYPE.id,
    on: "2027-01-31",
    eligible: !refused,
    reasons: refused
      ? [
          {
            code: "nachweis-expired",
            subject: "firm",
            nachweis: "installateurverzeichnis",
            scope: null,
            until: "2026-12-31",
            from: null,
            sentence: "Der Eintrag der Firma im Installateurverzeichnis endet am 31.12.2026, vor dem letzten Fälligkeitstag.",
          },
        ]
      : [],
    from: null,
  };
};

export function commit(arrivalId: string): Schemas["ArrivalResult"] {
  const found = arrivalOf(arrivalId);
  if (found.committed) throw new Refusal(409, "wrong-state", "Dieser Import ist schon abgeschlossen.");
  const checked = checkRows(found);
  const created: Job[] = [];
  for (const entry of checked) {
    if (entry.result.outcome !== "ready" || !entry.job) continue;
    const job = { ...entry.job, id: id("job") };
    job.history.push({ seq: 1, at: iso(db.now), by: byOf("coordinator"), from: null, to: "created", cause: "arrival", label: "Angelegt aus einer Liste", reason: null });
    entry.result.outcome = "created";
    created.push(job);
    db.jobs.push(job);
    event("job.created", job.reference, { job_id: job.id, job_type: job.job_type, covered: job.covered, ...(job.firm ? { firm: job.firm } : {}) }, job);
  }
  const covered = created.filter((job) => job.covered);
  const packages: Package[] = [];
  if (covered.length > 0) {
    const streets = new Map<string, Schemas["Street"]>();
    for (const job of covered) {
      const key = `${job.postcode} ${job.street}`;
      const street = streets.get(key) ?? { postcode: job.postcode, street: job.street, count: 0 };
      street.count += 1;
      streets.set(key, street);
    }
    const pkg: Package = {
      id: id("pak"),
      state: "proposed",
      state_label: PACKAGE_LABEL.proposed,
      firm: FIRM.id,
      firm_name: FIRM.name,
      job_type: JOB_TYPE.id,
      job_type_name: JOB_TYPE.name,
      count: covered.length,
      postcodes: [...new Set(covered.map((job) => job.postcode))].sort(),
      streets: [...streets.values()].sort((a, b) => a.postcode.localeCompare(b.postcode) || a.street.localeCompare(b.street, "de")),
      not_before: null,
      last_due: covered.map((job) => job.due).sort().at(-1) ?? "",
      prices: [
        { item: "done", label: "je erledigtem Auftrag", amount: "38.50" },
        { item: "wasted-trip", label: "je Fehlfahrt", amount: "12.00" },
      ],
      payment_term: "Zahlung 14 Tage nach der Wochenabrechnung",
      catalog_version: "2026.11.1",
      framework_version: "2026.11.1",
    };
    for (const job of covered) job.package_id = pkg.id;
    db.packages.push(pkg);
    packages.push(pkg);
  }
  found.committed = true;
  found.view = { ...found.view, state: "committed" };
  save();
  return { arrival_id: arrivalId, dry_run: false, summary: summarise(checked), rows: attention(checked), uncovered: uncoveredPostcodes(checked), packages: packages };
}

export function errorsCsv(arrivalId: string): string {
  const refused = checkRows(arrivalOf(arrivalId)).filter((entry) => entry.result.outcome === "refused");
  const lines = refused.map((entry) => [...entry.row.cells, entry.row.number, entry.result.faults.map((fault) => fault.sentence).join(" ")].join(";"));
  return `\ufeff${[...HEADERS, "Zeile", "Fehler"].join(";")}\r\n${lines.join("\r\n")}\r\n`;
}

// ── Pakete ───────────────────────────────────────────────────────────────────

const packageOf = (packageId: string): Package => {
  const pkg = db.packages.find((candidate) => candidate.id === packageId);
  if (!pkg) throw notFound();
  return pkg;
};

export const packages = (state?: string | null) => db.packages.filter((pkg) => !state || pkg.state === state);
export const packageRead = (packageId: string): Package => ({ ...packageOf(packageId), eligibility: eligibility() });

/** Who causes what, unless the caller says otherwise; the rest is the coordinator's. */
const ACTOR: Record<string, Schemas["ByKind"]> = {
  taken: "firm",
  declined: "firm",
  submitted: "firm",
  "visit-failed": "firm",
  "visit-abandoned": "firm",
  "line-objected": "firm",
  agreed: "firm",
  announced: "firm",
  "alternative-taken": "household",
  "client-stated": "coordinator",
  "no-answer": "pass",
  failed: "pass",
  settled: "pass",
};

const byOf = (kind: Schemas["ByKind"]): Schemas["By"] =>
  kind === "coordinator" ? { kind, name: OPERATOR.name } : kind === "firm" ? { kind, name: FIRM.name, firm: FIRM.id } : { kind };

/** Write a job's history entry and move it to `to`; the same state twice records what happened without a change. */
export const record = (job: Job, to: Job["state"], cause: string, label: string, reason: string | null = null, by: Schemas["ByKind"] = ACTOR[cause] ?? "coordinator") => {
  job.history.push({ seq: job.history.length + 1, at: iso(db.now), by: byOf(by), from: job.state, to, cause, label, reason } as Schemas["HistoryEntry"]);
  setJob(job, to);
};

const move = (packageId: string, to: Job["state"], cause: string, label: string, by?: Schemas["ByKind"]) => {
  for (const job of db.jobs.filter((candidate) => candidate.package_id === packageId && candidate.state !== "cancelled")) {
    record(job, to, cause, label, null, by);
    if (to === "placed") event("job.placed", job.reference, { job_id: job.id, firm: FIRM.id, firm_name: FIRM.name, package_id: packageId }, job);
  }
};

/** Five working days on, ending with that day in Europe/Berlin. */
function answerDue(): string {
  const day = new Date(db.now + 3_600_000);
  for (let left = 5; left > 0; ) {
    day.setUTCDate(day.getUTCDate() + 1);
    if (day.getUTCDay() !== 0 && day.getUTCDay() !== 6) left -= 1;
  }
  return day.toISOString().slice(0, 10);
}

const dueLine = (summary: { postcodes: string[]; last_due: string }) => `${formatPostcodes(summary.postcodes)} · bis ${formatDate(summary.last_due)}`;

function offerMail(target: Package, link: string): Mail {
  const title = `${target.count} ${target.job_type_name}`;
  const prices = target.prices.map((price) => `${formatMoney(price.amount)} ${price.label}`);
  const streets = target.streets.map((street) => `${street.postcode}  ${street.street}  ${street.count}`);
  const answer = `Antwort bis ${formatWeekday(target.answer_due ?? "")}`;
  const text = [
    AUFTRAGGEBER.name, "", title, dueLine(target), "", ...prices, target.payment_term, "", "Wo", ...streets, "", answer, "",
    "Paket ansehen und antworten:", link, "",
  ].join("\n");
  const esc = (value: string) => value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  const html = [
    `<!doctype html><html lang="de"><body><div style="max-width:600px;margin:0 auto;font-family:system-ui,sans-serif;line-height:1.5">`,
    `<p>${esc(AUFTRAGGEBER.name)}</p>`,
    `<h1 style="font-size:24px;margin:0">${esc(title)}</h1><p>${esc(dueLine(target))}</p>`,
    `<p>${prices.map(esc).join("<br>")}<br>${esc(target.payment_term)}</p>`,
    `<p><strong>Wo</strong></p><table>${target.streets.map((street) => `<tr><td>${esc(street.postcode)}</td><td>${esc(street.street)}</td><td align="right">${street.count}</td></tr>`).join("")}</table>`,
    `<p><strong>${esc(answer)}</strong></p>`,
    `<p><a href="${esc(link)}" style="display:inline-block;padding:14px 24px;background:#3d4bc7;color:#ffffff;border-radius:10px;text-decoration:none;font-weight:600">Paket ansehen und antworten</a></p>`,
    `</div></body></html>`,
  ].join("");
  return {
    id: id("mail"),
    to: "buero@elektro-meier.example",
    subject: `${title} in ${formatPostcodes(target.postcodes)} – Antwort bis ${formatDate(target.answer_due ?? "")}`,
    created_at: iso(db.now),
    text,
    html,
    links: [link],
  };
}

export function callOff(packageId: string, origin: string): Package {
  const target = packageOf(packageId);
  if (target.state !== "proposed" && target.state !== "unplaced") throw new Refusal(409, "wrong-state", "Dieses Paket ist schon abgerufen.");
  const answer = eligibility();
  if (!answer.eligible) {
    throw new Refusal(422, "not-eligible", "Die Firma darf dieses Paket nicht übernehmen.", answer.reasons.map((reason) => ({ field: "/firm", code: reason.code, sentence: reason.sentence })));
  }
  setPackage(target, "offered");
  target.answer_due = answerDue();
  delete target.answered_at;
  delete target.reason;
  delete target.note;
  move(packageId, "offered", "call-off", "Im Paket abgerufen");
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  const key = btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  for (const old of Object.keys(db.offers)) if (db.offers[old] === packageId) delete db.offers[old];
  db.offers[key] = packageId;
  db.mail.unshift(offerMail(target, `${origin}/a/${key}`));
  event("package.offered", target.id, { package_id: target.id, firm: target.firm, count: target.count, answer_due: target.answer_due });
  save();
  return packageRead(packageId);
}

function unplace(target: Package, reason: Schemas["Reason"], note?: string) {
  setPackage(target, "unplaced");
  target.answered_at = iso(db.now);
  target.reason = reason;
  if (note) target.note = note;
  move(target.id, "unplaced", reason.code, `Offen: ${reason.label}`, reason.code === "no-answer" ? "pass" : "firm");
  event("package.unplaced", target.id, { package_id: target.id, firm: target.firm, count: target.count, reason });
}

/** The deadline pass: an offered Paket past its answer day becomes unplaced; then what waits for a subscriber is sent. */
function pass() {
  money.pass();
  hooks.pass();
  for (const target of db.packages) {
    if (target.state !== "offered" || !target.answer_due) continue;
    if (db.now > Date.parse(`${target.answer_due}T23:59:59+01:00`)) {
      unplace(target, { code: "no-answer", label: `Keine Antwort bis ${formatDate(target.answer_due)}` });
    }
  }
}

// ── The offer ────────────────────────────────────────────────────────────────

const DECLINE: Record<Schemas["DeclineCode"], string> = {
  "no-capacity": "Keine Kapazität",
  "outside-area": "Außerhalb unseres Gebiets",
  price: "Der Preis passt nicht",
  other: "Anderes",
};

const offered = (key: string): Package => {
  const packageId = db.offers[key];
  if (!packageId) throw new Refusal(404, "not-found", "Diesen Link gibt es nicht (mehr).");
  return packageOf(packageId);
};

export function offer(key: string): Schemas["Offer"] {
  const target = offered(key);
  const { job_type_name, count, postcodes, streets, not_before, last_due, prices, payment_term } = target;
  return {
    state: target.state === "proposed" ? "unplaced" : target.state,
    auftraggeber: { name: AUFTRAGGEBER.name },
    package: { job_type_name, count, postcodes, streets, not_before, last_due, prices, payment_term },
    answer_due: target.answer_due ?? "",
    ...(target.answered_at ? { answered_at: target.answered_at } : {}),
    ...(target.reason ? { reason: target.reason } : {}),
    ...(target.state === "taken"
      ? {
          jobs: db.jobs
            .filter((job) => job.package_id === target.id && job.state === "placed")
            .map((job) => ({
              location_label: job.location_label,
              reference: job.reference,
              street: job.street,
              house_number: job.document.site.house_number,
              addition: job.document.site.addition ?? null,
              postcode: job.postcode,
              town: job.town,
              customer_name: job.customer_name,
              serial: job.serial,
              due: job.due,
            })),
        }
      : {}),
  };
}

const stillOffered = (target: Package) => {
  if (target.state !== "offered") throw new Refusal(409, "wrong-state", "Dieses Paket ist nicht mehr offen.");
};

export function take(key: string): Schemas["Offer"] {
  const target = offered(key);
  stillOffered(target);
  setPackage(target, "taken");
  target.answered_at = iso(db.now);
  move(target.id, "placed", "taken", `Vergeben an ${FIRM.name}`);
  event("package.taken", target.id, { package_id: target.id, firm: target.firm, count: target.count });
  visit.sendFirmLink(location.origin, target);
  save();
  return offer(key);
}

export function decline(key: string, reason: Schemas["DeclineCode"], note?: string): Schemas["Offer"] {
  const target = offered(key);
  stillOffered(target);
  if (!(reason in DECLINE)) throw new Refusal(422, "invalid-input", "Bitte einen Grund wählen.");
  if (reason === "other" && !note?.trim()) {
    throw new Refusal(422, "invalid-input", "Bitte kurz schreiben, woran es liegt.", [{ field: "/note", code: "missing", sentence: "Bitte kurz schreiben, woran es liegt." }]);
  }
  unplace(target, { code: reason, label: DECLINE[reason] }, note?.trim());
  save();
  return offer(key);
}

// ── Reads ────────────────────────────────────────────────────────────────────

/** What an Eingang row points at when it is about a Paket or a postcode. */
export const NO_TARGET = { job_id: null, flag_id: null, subscription_id: null, firm: null, firm_name: null, statement_id: null };

export function inbox(): { items: C.InboxItem[] } {
  const items: C.InboxItem[] = db.packages
    .filter((target) => target.state === "unplaced")
    .map((target) => ({
      kind: "package-unplaced",
      title: `${target.count} ${target.job_type_name} · ${target.firm_name}`,
      reason: target.reason?.code === "no-answer" ? `${target.reason.label}.` : `Die Firma schafft es nicht: ${target.reason?.label ?? ""}.`,
      since: target.answered_at ?? iso(db.now),
      package_id: target.id,
      postcodes: target.postcodes,
      count: target.count,
      action: { label: "Erneut abrufen", kind: "call-off" },
      ...NO_TARGET,
    }));
  const uncovered = new Map<string, Job[]>();
  for (const job of db.jobs) if (!job.covered && job.state !== "cancelled") uncovered.set(job.postcode, [...(uncovered.get(job.postcode) ?? []), job]);
  for (const [postcode, jobs] of uncovered) {
    items.push({
      kind: "jobs-uncovered",
      title: jobs.length === 1 ? "1 Auftrag ohne Rahmenvertrag" : `${jobs.length} Aufträge ohne Rahmenvertrag`,
      reason: `Kein Rahmenvertrag deckt ${postcode} ab.`,
      since: jobs[0]?.created_at ?? iso(db.now),
      postcodes: [postcode],
      count: jobs.length,
      action: { label: "Aufträge zeigen", kind: "show-jobs" },
      ...NO_TARGET,
    });
  }
  items.push(...visit.inboxItems(), ...hooks.inboxItems().map((item) => ({ ...item, statement_id: null, firm_name: null })));
  return { items };
}

export function jobs(query: URLSearchParams): C.Page<C.JobListItem> {
  const q = (query.get("q") ?? "").trim().toLowerCase();
  const state = query.get("state");
  const packageId = query.get("package");
  const covered = query.get("covered");
  const more = money.listFilter(query);
  const found = db.jobs.filter(
    (job) =>
      (!q || [job.reference, job.serial ?? "", job.street, job.postcode, job.customer_name].some((value) => value.toLowerCase().startsWith(q))) &&
      (!state || job.state === state) &&
      (!packageId || job.package_id === packageId) &&
      (covered === null || String(job.covered) === covered) &&
      more(job),
  );
  if (query.get("record") === "true") found.sort(money.recordOrder);
  const start = Number(query.get("cursor") ?? 0);
  const limit = Math.min(Number(query.get("limit") ?? 100), 500);
  const items = found
    .slice(start, start + limit)
    .map((job) => {
      const { document: _d, catalog_version: _c, not_before: _n, created_at: _a, history: _h, attempts_allowed: _t, ...item } = job;
      return { ...item, visit_open: visit.openVisit(item.id) !== undefined, ...money.listAdditions(job) };
    });
  return { items, next_cursor: start + limit < found.length ? String(start + limit) : null };
}

const jobOf = (jobId: string): Job => {
  const job = db.jobs.find((candidate) => candidate.id === jobId);
  if (!job) throw notFound();
  return job;
};

/** A job as the coordinator reads it: with its visits, its result and its flags, and no word about who is assigned. */
export const job = (jobId: string): C.Job => {
  const found = jobOf(jobId);
  return { ...found, visit_open: visit.openVisit(jobId) !== undefined, visits: visit.visitViews(jobId), result: visit.resultRef(jobId), flags: visit.flagsOf(jobId), policy: visit.policyOf(found), ...money.jobAdditions(found) };
};

export function why(jobId: string): Schemas["Why"] {
  const found = jobOf(jobId);
  return {
    assignment: {
      covered: found.covered,
      ...(found.firm && found.firm_name ? { firm: found.firm, firm_name: found.firm_name, lot: FIRM.lot } : {}),
      sentence: found.covered
        ? `${found.postcode} liegt im Los „Musterstadt Mitte“ von ${FIRM.name}.`
        : `Kein Rahmenvertrag deckt ${found.postcode} ab.`,
    },
    eligibility: found.covered ? { ...eligibility(), on: found.due } : null,
  };
}

/** The Auftraggeber states the window it agreed: a higher revision replaces it, the same again changes nothing, anything else is stale. */
export function stateAppointment(jobId: string, input: Schemas["ClientAppointmentInput"]): C.Job {
  const found = jobOf(jobId);
  if (!found.client_owned) throw new Refusal(422, "invalid-input", "Der Termin lässt sich so nicht festhalten.", [{ field: "", code: "not-client-owned", sentence: "Den Termin für diese Arbeit vereinbart die Firma, nicht der Auftraggeber." }]);
  const faults: Schemas["Fault"][] = [];
  if (!input.from || !input.until || input.from >= input.until) faults.push({ field: "/from", code: "window-required", sentence: "Für diese Arbeit braucht der Termin ein Zeitfenster mit zwei Uhrzeiten, keinen halben oder ganzen Tag." });
  if (input.day < money.today()) faults.push({ field: "/day", code: "past", sentence: "Der Tag liegt in der Vergangenheit." });
  if (faults.length > 0) throw new Refusal(422, "invalid-input", "Der Termin lässt sich so nicht festhalten.", faults);
  if (!["created", "offered", "placed", "unplaced"].includes(found.state)) throw new Refusal(409, "wrong-state", "Der Auftrag ist beendet oder storniert; er hat keinen Termin mehr.");
  if (visit.openVisit(jobId)) throw new Refusal(409, "wrong-state", "Der Besuch hat begonnen; der Termin lässt sich jetzt nicht mehr ändern.");
  const current = found.agreed?.revision ?? null;
  const same = found.agreed?.on === input.day && found.agreed.from === input.from && found.agreed.until === input.until;
  if (current !== null && input.revision === current && same) return job(jobId);
  if (current !== null && input.revision <= current) throw new Refusal(409, "conflict", `Der Auftraggeber hat für diesen Auftrag schon Stand ${current} bestätigt; nur ein höherer Stand ersetzt ihn.`);
  found.agreed = { on: input.day, from: input.from ?? null, until: input.until ?? null, half_day: null, basis: "client", revision: input.revision, alternative: null };
  found.day_request = null;
  const assignment = db.assignments[jobId];
  if (assignment) assignment.day = input.day;
  record(found, found.state, "client-stated", "Der Auftraggeber hat den Termin bestätigt");
  const performer = found.state === "placed" ? found.firm_name : null;
  event(
    "visit.scheduled",
    found.reference,
    {
      profile: "appointment@1",
      appointment: { id: found.id },
      status: "confirmed",
      on: { date: input.day, zone: "Europe/Berlin" },
      from: input.from,
      until: input.until,
      ...(performer ? { performer } : {}),
      extensions: { "de.fieldlink": { job_id: found.id, firm: performer ? found.firm : null, basis: "client", revision: input.revision } },
    },
    found,
  );
  save();
  return job(jobId);
}

export function cancel(jobId: string, reason: string): C.Job {
  const found = jobOf(jobId);
  const open = visit.openVisit(jobId);
  if (open) throw new Refusal(409, "already-started", `Der Besuch hat am ${formatDate(open.started_at)} begonnen.`, undefined, { started_at: open.started_at });
  if (found.state === "cancelled") throw new Refusal(409, "wrong-state", "Dieser Auftrag ist schon storniert.");
  if (found.state === "submitted" || found.state === "failed" || found.state === "accepted" || found.state === "settled") throw new Refusal(409, "wrong-state", "Dieser Auftrag ist schon beendet.");
  record(found, "cancelled", "cancelled", "Storniert", reason);
  delete db.assignments[jobId];
  // The reason is a person's own words: it stays in the history.
  const agreed = found.agreed;
  const at = iso(db.now);
  event("job.cancelled", found.reference, { job_id: found.id, reason: "Vom Auftraggeber storniert", cancelled_at: at, cancelled_by: "client", appointment_called_off: Boolean(agreed) }, found);
  // An agreed day is called off as `appointment@1`, with the day and slot that were agreed.
  if (agreed) {
    const slot = agreed.from && agreed.until ? { from: agreed.from, until: agreed.until } : agreed.half_day ? { half_day: agreed.half_day } : {};
    event(
      "visit.cancelled",
      found.reference,
      {
        profile: "appointment@1",
        appointment: { id: found.id },
        status: "cancelled",
        on: { date: agreed.on, zone: "Europe/Berlin" },
        ...slot,
        ...(found.firm_name ? { performer: found.firm_name } : {}),
        reason: "Vom Auftraggeber storniert",
        cancelled_at: at,
        cancelled_by: "client",
        extensions: { "de.fieldlink": { job_id: found.id, firm: FIRM.id } },
      },
      found,
    );
  }
  save();
  return job(jobId);
}

export function events(after: number, limit: number, subject?: string): Schemas["EventList"] {
  if (subject === undefined) {
    const items = db.events.slice(after, after + limit);
    return { items, next: after + items.length };
  }
  const found = db.events
    .map((event, index) => ({ event, position: index + 1 }))
    .filter(({ event, position }) => position > after && event.subject === subject)
    .slice(0, limit);
  return { items: found.map(({ event }) => event), next: found.at(-1)?.position ?? after };
}

/** What the other parts of the mock need of this one. */
export const world = {
  get db() {
    return db;
  },
  save,
  id,
  iso,
  event,
  notFound,
  jobOf,
  jobView: (jobId: string) => job(jobId),
  /** Move the clock, and let the passes run as after any move. */
  setNow: (now: number) => void setClock(now),
};

export const clock = (): Schemas["Clock"] => ({ now: iso(db.now), simulated: true });
export function setClock(now: number) {
  db.now = now;
  pass();
  save();
  return clock();
}
export const advance = (days: number, hours: number) => setClock(db.now + days * 86_400_000 + hours * 3_600_000);

export const mailList = (): Schemas["MailList"] => ({ items: db.mail.map(({ id: mailId, to, subject, created_at }) => ({ id: mailId, to, subject, created_at })) });
export const mail = (mailId: string): Mail => {
  const found = db.mail.find((candidate) => candidate.id === mailId);
  if (!found) throw notFound();
  return found;
};

/** Walk the road up to an open offer and give its key; for tests. */
export function seedOffer(origin = location.origin): { key: string; packageId: string } {
  const view = upload("liste.csv");
  const result = commit(view.id);
  const packageId = result.packages?.[0]?.id ?? "";
  callOff(packageId, origin);
  const key = Object.keys(db.offers).find((candidate) => db.offers[candidate] === packageId) ?? "";
  return { key, packageId };
}
