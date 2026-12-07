// Worlds for tests and for looking at a screen in mock mode: each walks the
// road by the mock's own functions up to a point and says what it made.
import type { Schemas } from "../api/lite";
import { filtersOf } from "../desk/subscriptions/filters";
import * as db from "./db";
import * as hooks from "./hooks";
import * as money from "./money";
import { samplePhoto } from "./photos";
import * as visit from "./visit";

const STREET = { postcode: "48143", street: "Hauptstraße" };

/** A taken Paket: the firm has its workspace link. */
export function seedTaken() {
  const { key, packageId } = db.seedOffer();
  db.take(key);
  return { offerKey: key, packageId, firmKey: db.world.db.firmLink?.key ?? "" };
}

/** Jonas Keller has a link and the eight jobs of Hauptstraße for today. */
export function seedAssigned(person = "jonas-keller") {
  const taken = seedTaken();
  const link = visit.createMonteurLink(person, location.origin);
  visit.assign({ person, day: visit.today(), jobs: null, street: STREET });
  const jobs = visit.firmJobList(new URLSearchParams(STREET)).items;
  return { ...taken, person, monteurKey: link.url.split("#")[1] ?? "", jobs };
}

/** The job with two registers, started by Jonas. */
export function seedStarted() {
  const assigned = seedAssigned();
  const job = assigned.jobs[1];
  if (!job) throw new Error("no job to start");
  const started = visit.startVisit(assigned.person, job.id).visit;
  return { ...assigned, job, visit: started };
}

const picture = (name: string, retake = 0) => samplePhoto(name, retake) ?? new Uint8Array();

/** A complete submission for the started job; with `keep`, the new meter's photo stays blurred and is kept with a reason. */
export function submission(person: string, visitId: string, serial: string, keep = false): Schemas["SubmitVisit"] {
  const old = visit.upload(person, visitId, "old-photo", picture("alt-zaehler.jpg"));
  let fresh = visit.upload(person, visitId, "new-photo", picture(keep ? "neu-zaehler-unscharf.jpg" : "neu-zaehler.jpg"));
  if (keep) for (let retake = 1; retake <= 2; retake += 1) fresh = visit.upload(person, visitId, "new-photo", picture("neu-zaehler-unscharf.jpg", retake));
  return {
    captures: {
      "old-serial": { kind: "scan", value: serial, entered: "typed" },
      "old-reading": { kind: "reading", values: { "1.8.1": "45210.5", "1.8.2": "1200" } },
      "old-photo": { kind: "photo", digest: old.digest, kept: null },
      "new-serial": { kind: "scan", value: "{V1\r\nAA1ESY1160777001\r\n}", entered: "scanned" },
      "new-reading": { kind: "reading", values: { "1.8.1": "0", "1.8.2": "0" } },
      "new-photo": { kind: "photo", digest: fresh.digest, kept: keep ? { reason: "too-dark", note: null } : null },
      marks: { kind: "choice", option: "intact" },
    },
  };
}

/** A submitted job; with `keep`, one photo was kept with a reason and Eingang has its row. */
export function seedSubmitted(keep = false) {
  const started = seedStarted();
  const ended = visit.submit(started.person, started.visit.id, submission(started.person, started.visit.id, started.job.serial ?? "", keep));
  return { ...started, ended };
}

/** One visit ended as „Kein Zugang": the job stays with the firm, one failed visit counted. */
export function seedFailedVisit() {
  const started = seedStarted();
  const door = visit.upload(started.person, started.visit.id, "outcome", picture("tuer.jpg"));
  const ended = visit.outcome(started.person, started.visit.id, { outcome: "no-access", reason: "room-locked", note: "Hausmeister nicht erreichbar", photo: door.digest });
  return { ...started, ended };
}

/** The same job failed a second time: it has failed and Eingang has its row. */
export function seedFailedJob() {
  const first = seedFailedVisit();
  const again = visit.startVisit(first.person, first.job.id).visit;
  const door = visit.upload(first.person, again.id, "outcome", picture("tuer.jpg"));
  const ended = visit.outcome(first.person, again.id, { outcome: "no-access", reason: "access-refused", note: null, photo: door.digest });
  return { ...first, ended };
}

/** A subscription to the built-in receiver for job and visit events; `fail` makes the receiver answer 500. */
export function seedSubscription(fail = false) {
  return hooks.create({ name: "Testempfänger", url: `${location.origin}/api/v1/dev/sink${fail ? "?fail=1" : ""}`, filters: filtersOf(["job", "visit"]) });
}

/** What `POST /dev/play` does by the mock's own functions, one step each. */
export function playHooks(): money.PlayHooks {
  return {
    importList: () => {
      db.commit(db.upload("liste.csv").id);
    },
    take: () => {
      const pkg = db.packages().find((candidate) => candidate.state === "proposed" || candidate.state === "offered" || candidate.state === "unplaced");
      if (!pkg) return;
      if (pkg.state !== "offered") db.callOff(pkg.id, location.origin);
      const key = Object.keys(db.world.db.offers).find((candidate) => db.world.db.offers[candidate] === pkg.id);
      if (key) db.take(key);
    },
    submit: () => {
      const placed = db.world.db.jobs.filter((job) => job.state === "placed");
      const job = placed.find((candidate) => candidate.reference === "PM-4712") ?? placed[0];
      if (!job) return null;
      const person = "jonas-keller";
      visit.devMonteurKey(person);
      visit.assign({ person, day: visit.today(), jobs: [job.id], street: null });
      const started = visit.startVisit(person, job.id).visit;
      visit.submit(person, started.id, submission(person, started.id, job.serial ?? ""));
      return db.world.jobOf(job.id);
    },
  };
}

/** A submitted job past its date: the pass accepted it by lapse. */
export function seedAccepted(keep = false) {
  const submitted = seedSubmitted(keep);
  const notice = db.job(submitted.job.id).notice;
  if (notice) db.setClock(money.dayStart(money.addDays(notice.accept_by, 1)) + 5 * 60_000);
  return { ...submitted, job: db.job(submitted.job.id) };
}

/** An accepted job whose week the pass has sealed. */
export function seedSealed() {
  const accepted = seedAccepted();
  const line = accepted.job.money.lines.find((candidate) => candidate.kind === "accepted");
  if (line) db.setClock(money.dayStart(line.seal_on) + 5 * 60_000);
  return { ...accepted, job: db.job(accepted.job.id), statementId: line?.statement_id ?? "" };
}

/** Jonas submits the n-th job of his street as well; with `keep`, a photo kept with a reason. */
export function submitJob(person: string, jobId: string, keep = false) {
  const started = visit.startVisit(person, jobId).visit;
  const job = db.world.jobOf(jobId);
  const filled = submission(person, started.id, job.serial ?? "", keep);
  // Each register of the job read, whichever registers it has.
  const registers = job.document.registers?.length ? job.document.registers.map((register) => register.code) : ["1.8.0"];
  const reading = (value: string) => ({ kind: "reading" as const, values: Object.fromEntries(registers.map((code) => [code, value])) });
  visit.submit(person, started.id, { captures: { ...filled.captures, "old-reading": reading("45210.5"), "new-reading": reading("0") } });
  return db.job(jobId);
}

/** Three submitted jobs of Hauptstraße: one plain, one with a kept photo, and the sample PM-4718. */
export function seedWaiting() {
  const assigned = seedAssigned();
  const sample = assigned.jobs.find((job) => db.world.jobOf(job.id).reference === "PM-4718");
  const others = assigned.jobs.filter((job) => job.id !== sample?.id);
  const plain = submitJob(assigned.person, others[0]?.id ?? "");
  const kept = submitJob(assigned.person, others[1]?.id ?? "", true);
  const sampled = sample ? submitJob(assigned.person, sample.id) : null;
  return { ...assigned, plain, kept, sampled };
}
