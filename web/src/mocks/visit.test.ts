// The mock decides as the contract says the service does: these tests hold the
// stand-in to that, so that a screen tested against it is tested against the rules.
import { describe, expect, it } from "vitest";
import { repositoryText } from "../test/module";
import { CATALOG_FILES } from "./catalog";
import * as db from "./db";
import * as hooks from "./hooks";
import { samplePhoto } from "./photos";
import { seedAssigned, seedFailedJob, seedFailedVisit, seedStarted, seedSubmitted, seedSubscription, seedTaken, submission } from "./seed";
import * as visit from "./visit";

const refusal = (act: () => unknown): db.Refusal => {
  try {
    act();
  } catch (error) {
    if (error instanceof db.Refusal) return error;
    throw error;
  }
  throw new Error("was not refused");
};
const picture = (name: string, retake = 0) => samplePhoto(name, retake) ?? new Uint8Array();

describe("the sample catalogue Einsatz reads", () => {
  const sample = (path: string) => repositoryText(`catalog/example-msb/${path}`) ?? "";
  // The mock states only what a job type's steps need; comments and alignment are the catalogue's own.
  const bare = (text: string) =>
    text
      .split("\n")
      .map((line) => line.replace(/\s+#.*$/, "").replace(/\s+/g, " ").trim())
      .filter((line) => line && !line.startsWith("#"))
      .join("\n");
  it.each(CATALOG_FILES)("$path says what the catalogue's file says", ({ path, text }) => {
    expect(bare(text)).toBe(bare(sample(path)));
  });
});

describe("the firm's workspace", () => {
  it("has a link after a take, and its e-mail holds no house number, name or serial", () => {
    const { firmKey } = seedTaken();
    expect(firmKey).toMatch(/^flf_[A-Za-z0-9_-]{43}$/);
    const mail = db.mail(db.mailList().items[0]?.id ?? "");
    expect(mail.subject).toBe("Euer Arbeitsbereich bei Stadtwerke Musterstadt");
    expect(mail.text).toContain(`/f#${firmKey}`);
    expect(mail.text).not.toMatch(/1ESY|Müller|Hauptstraße/);
    expect(() => visit.firmOf(firmKey)).not.toThrow();
    expect(refusal(() => visit.firmOf(`flf_${"x".repeat(43)}`)).status).toBe(401);
  });

  it("counts by street and refuses a person whose record has ended, assigning nothing", () => {
    seedTaken();
    expect(visit.firmHome().counts).toEqual({ open: 36, assigned: 0, done: 0, failed: 0 });
    const refused = refusal(() => visit.assign({ person: "lea-brandt", day: visit.today(), jobs: null, street: { postcode: "48143", street: "Hauptstraße" } }));
    expect(refused.code).toBe("not-eligible");
    expect(refused.faults?.[0]?.sentence).toContain("31.10.2026");
    expect(visit.firmHome().counts.assigned).toBe(0);
    expect(refusal(() => visit.createMonteurLink("nobody", "http://x")).status).toBe(404);
  });

  it("gives Jonas one building with four meters", () => {
    const { person } = seedAssigned();
    const day = visit.fieldDay(person, null);
    expect(day.buildings.map((building) => [`${building.street} ${building.house_number}${building.addition ? ` ${building.addition}` : ""}`, building.jobs.length])).toEqual([
      ["Hauptstraße 12", 4],
      ["Hauptstraße 12 a", 1],
      ["Hauptstraße 13", 1],
      ["Hauptstraße 15", 1],
      ["Hauptstraße 17", 1],
    ]);
    expect(visit.fieldHome(person).days).toEqual([{ day: "2026-11-19", open: 8 }]);
    expect(visit.fieldSerials(person).items).toHaveLength(8);
  });
});

describe("a visit", () => {
  it("measures a photo by its name and allows keeping from the third different picture", () => {
    const { person, visit: started } = seedStarted();
    expect(visit.upload(person, started.id, "old-photo", picture("alt-zaehler.jpg"))).toMatchObject({ sharp: true, sharpness: 412, upload: 1, may_keep: false });
    // The same file sent again is the photo already held, and no retake.
    const blurred = [0, 0, 1, 1, 2].map((retake) => visit.upload(person, started.id, "new-photo", picture("neu-zaehler-unscharf.jpg", retake)));
    expect(blurred.map((photo) => [photo.sharp, photo.sharpness, photo.upload, photo.may_keep])).toEqual([
      [false, 31, 1, false],
      [false, 31, 1, false],
      [false, 31, 2, false],
      [false, 31, 2, false],
      [false, 31, 3, true],
    ]);
    expect(visit.upload(person, started.id, "new-photo", picture("neu-zaehler-dunkel.jpg"))).toMatchObject({ sharp: true, brightness: 22 });
    expect(refusal(() => visit.upload(person, started.id, "new-photo", new TextEncoder().encode("<html>"))).detail).toBe("Das ist kein JPEG-Foto.");
    expect(refusal(() => visit.upload(person, started.id, "marks", picture("tuer.jpg"))).code).toBe("invalid-input");
  });

  it("is not complete with a blurred photo, a kept one too early, a missing reading or another meter's serial", () => {
    const { person, visit: started, job } = seedStarted();
    const body = submission(person, started.id, job.serial ?? "");
    const blurred = visit.upload(person, started.id, "new-photo", picture("neu-zaehler-unscharf.jpg"));
    const faults = (captures: Record<string, unknown>) => refusal(() => visit.submit(person, started.id, { ...body, captures: { ...body.captures, ...captures } as typeof body.captures })).faults;

    expect(faults({ "new-photo": { kind: "photo", digest: blurred.digest, kept: null } })).toMatchObject([{ field: "/captures/new-photo", code: "check-failed" }]);
    // One upload is no two retakes: the reason is ignored.
    expect(faults({ "new-photo": { kind: "photo", digest: blurred.digest, kept: { reason: "too-dark", note: null } } })).toMatchObject([{ code: "check-failed" }]);
    expect(faults({ "old-reading": { kind: "reading", values: { "1.8.1": "45210.5" } } })).toMatchObject([{ field: "/captures/old-reading/values/1.8.2", code: "missing" }]);
    expect(faults({ "old-serial": { kind: "scan", value: "1ESY0000000000", entered: "typed" } })).toMatchObject([{ field: "/captures/old-serial", code: "mismatch" }]);
    expect(faults({ "new-photo": { kind: "photo", digest: "sha256:of-another-visit", kept: null } })).toMatchObject([{ code: "missing" }]);
    expect(db.job(job.id).state).toBe("placed");
  });

  it("submitted twice with the same content answers the same, with other content is refused", () => {
    const { person, visit: started, job, ended } = seedSubmitted(true);
    expect(ended.summary).toMatchObject({ title: "Erledigt.", recipient: "Stadtwerke Musterstadt", held: true });
    expect(ended.summary.lines).toContainEqual({ label: "1.8.1", value: "45.210,5 kWh" });
    expect(ended.summary.next_job_id).not.toBeNull();
    const stored = db.job(job.id);
    expect(stored.state).toBe("submitted");
    expect(stored.visits[0]).toMatchObject({ state: "submitted", person: { id: "jonas-keller", name: "Jonas Keller" } });
    expect(stored.flags).toMatchObject([{ kind: "photo-kept", sentence: "Ein Foto wurde mit Begründung behalten: Zu dunkel im Raum. Ohne Einwand gilt der Auftrag am 03.12.2026 als abgenommen.", seen_at: null }]);
    expect(visit.result(job.id)).toMatchObject({ shape: "device-change.v1", outcome: "done", new_device: { serial: "1ESY1160777001", scan: { entered: "scanned" } } });

    const body = { captures: db.world.db.visits[0]?.captures ?? {} };
    expect(visit.submit(person, started.id, body)).toEqual(ended);
    expect(refusal(() => visit.submit(person, started.id, { captures: { ...body.captures, marks: { kind: "choice", option: "damaged" } } })).code).toBe("wrong-state");
    expect(db.events(0, 500).items.filter((event) => event.type === "de.fieldlink.job.submitted")).toHaveLength(1);
  });

  it("leaves no serial, reading, name or note in an event", () => {
    const { job } = seedSubmitted(true);
    seedFailedVisitOn();
    const events = JSON.stringify(db.events(0, 500).items.filter((event) => /job\.submitted|visit\.failed|job\.failed/.test(event.type)));
    for (const secret of [job.serial ?? "–", "1ESY1160777001", "45210", job.customer_name, "Jonas", "Hausmeister", job.street]) expect(events).not.toContain(secret);
  });

  it("ends as „Kein Zugang“ once and stays with the firm, twice and has failed", () => {
    const first = seedFailedVisit();
    expect(first.ended.summary).toMatchObject({ title: "Besuch beendet.", lines: [{ label: "Kein Zugang", value: "Zählerraum verschlossen" }, { label: "Verantwortlich", value: "Kunde" }] });
    expect(db.job(first.job.id)).toMatchObject({ state: "placed", failed_visits: 1, attempts_allowed: 2 });
    expect(visit.fieldDay(first.person, null).buildings[0]?.jobs.some((job) => job.id === first.job.id && job.state === "open")).toBe(true);
    db.reset();

    const failed = seedFailedJob();
    const job = db.job(failed.job.id);
    expect(job).toMatchObject({ state: "failed", failed_visits: 2 });
    expect(job.flags).toMatchObject([{ kind: "job-failed", sentence: "Der Auftrag ist gescheitert: Kein Zugang." }]);
    expect(visit.result(job.id)).toMatchObject({ outcome: "failed", visit: null, failed_visits: [{ attempt: 1 }, { attempt: 2 }] });
    expect(db.inbox().items.find((item) => item.kind === "job-failed")).toMatchObject({ reason: "Gescheitert nach 2 Besuchen: Kein Zugang. Verantwortlich: Kunde.", job_id: job.id });
    const types = db.events(0, 500).items.map((event) => event.type).filter((type) => /visit|job\.failed/.test(type));
    expect(types).toEqual(["de.fieldlink.visit.failed", "de.fieldlink.visit.failed", "de.fieldlink.job.failed"]);
  });

  it("demands the photo and the note an outcome asks for", () => {
    const { person, visit: started } = seedStarted();
    expect(refusal(() => visit.outcome(person, started.id, { outcome: "no-access", reason: "room-locked", note: null, photo: null })).faults).toMatchObject([{ field: "/photo" }]);
    expect(refusal(() => visit.outcome(person, started.id, { outcome: "aborted", reason: "other", note: " ", photo: null })).faults).toMatchObject([{ field: "/note" }]);
    expect(refusal(() => visit.outcome(person, started.id, { outcome: "finding", reason: "room-locked", note: null, photo: null })).faults?.map((fault) => fault.field)).toEqual(["/reason", "/photo"]);
    expect(visit.outcome(person, started.id, { outcome: "nobody-home", reason: null, note: null, photo: null }).summary.lines[1]).toEqual({ label: "Verantwortlich", value: "niemand" });
  });

  it("that was not begun counts for nothing, and a cancel during a visit names the instant", () => {
    const { person, visit: started, job } = seedStarted();
    const refused = refusal(() => db.cancel(job.id, "doppelt"));
    expect(refused).toMatchObject({ status: 409, code: "already-started", extra: { started_at: started.started_at } });
    visit.upload(person, started.id, "old-photo", picture("alt-zaehler.jpg"));
    expect(visit.abandon(person, started.id).job).toMatchObject({ state: "open", failed_visits: 0, visit: null });
    expect(db.world.db.photos).toEqual([]);
    expect(db.job(job.id).visits).toEqual([]);
  });

  it("is ended as not begun when its assignment is removed or the Monteur's link is revoked", () => {
    const { person, visit: started, job, jobs, monteurKey } = seedStarted();
    expect(visit.unassign([job.id])).toEqual({ removed: 1, abandoned: 1 });
    expect(db.world.db.visits.find((row) => row.id === started.id)?.state).toBe("abandoned");
    expect(db.job(job.id)).toMatchObject({ state: "placed", failed_visits: 0 });
    expect(db.job(job.id).history.at(-1)).toMatchObject({ cause: "visit-abandoned", reason: null });

    const again = visit.startVisit(person, jobs[2]?.id ?? "").visit;
    visit.revokeMonteurLink(person);
    expect(db.world.db.visits.find((row) => row.id === again.id)?.state).toBe("abandoned");
    expect(refusal(() => visit.personOf(monteurKey)).status).toBe(401);
  });

  it("does not begin before the job's first day, and a cancel keeps its reason in the history only", () => {
    const { person, jobs } = seedAssigned();
    const job = jobs[0];
    if (!job) throw new Error("no job");
    (db.world.db.jobs.find((candidate) => candidate.id === job.id) as { not_before: string }).not_before = "2026-12-01";
    expect(refusal(() => visit.startVisit(person, job.id))).toMatchObject({ status: 422, code: "invalid-input", detail: "Dieser Auftrag darf erst ab dem 01.12.2026 ausgeführt werden.", faults: [{ field: "/day", code: "before-not-before" }] });
    db.cancel(job.id, "doppelt angelegt");
    expect(db.job(job.id).history.at(-1)).toMatchObject({ cause: "cancelled", label: "Storniert", reason: "doppelt angelegt" });
    const items = db.events(0, 500).items;
    const cancelled = items.find((event) => event.type === "de.fieldlink.job.cancelled");
    expect(cancelled?.dataschema).toBe("https://fieldlink.dev/schemas/events/v1/de.fieldlink.job.cancelled.json");
    expect(cancelled?.data).toMatchObject({ job_id: job.id, client_reference: job.reference, reason: "Vom Auftraggeber storniert", cancelled_by: "client", appointment_called_off: false });
    // No day was agreed: no appointment is called off.
    expect(items.some((event) => event.type === "de.fieldlink.visit.cancelled")).toBe(false);
  });

  it("is hidden from the coordinator's reads while it is open: no person, no assignment", () => {
    const { job } = seedStarted();
    const read = JSON.stringify([db.job(job.id), db.jobs(new URLSearchParams()), db.inbox()]);
    expect(read).not.toMatch(/jonas|Jonas|assignment/);
    expect(db.job(job.id)).toMatchObject({ visit_open: true, visits: [{ state: "open", person: null, eligibility: null }] });
  });
});

/** A second road in the same world: another job of the building ends as „Kein Zugang". */
function seedFailedVisitOn() {
  const state = db.world.db;
  const [jobId] = Object.keys(state.assignments);
  if (!jobId) throw new Error("nothing assigned");
  const started = visit.startVisit("jonas-keller", jobId).visit;
  const door = visit.upload("jonas-keller", started.id, "outcome", picture("tuer.jpg"));
  visit.outcome("jonas-keller", started.id, { outcome: "no-access", reason: "room-locked", note: "Hausmeister nicht erreichbar", photo: door.digest });
}

describe("subscriptions", () => {
  it("refuse an address that is not https, carries credentials or is not public", () => {
    const fault = (url: string) => refusal(() => hooks.create({ name: "x", url, filters: [{ prefix: { type: "de.fieldlink." } }] })).faults?.[0];
    expect(fault("http://example.org/hook")).toMatchObject({ field: "/url", code: "not-https", sentence: "Die Adresse muss mit https beginnen." });
    expect(fault("https://user:pw@example.org/hook")).toMatchObject({ code: "credentials" });
    for (const host of ["127.0.0.1", "10.0.0.5", "169.254.169.254", "[::1]", "192.168.1.10", "intranet"]) expect(fault(`https://${host}/x`), host).toMatchObject({ code: "not-public" });
    expect(refusal(() => hooks.create({ name: "x", url: "https://example.org/hook", filters: [] })).faults).toMatchObject([{ field: "/filters", code: "missing" }]);
    expect(hooks.list().items).toEqual([]);
  });

  it("show a secret at creation and at renewal and in no read", () => {
    const made = seedSubscription();
    expect(made.secret).toMatch(/^whsec_/);
    expect(JSON.stringify([hooks.list(), hooks.one(made.subscription.id)])).not.toContain("whsec_");
    const renewed = hooks.renew(made.subscription.id);
    expect(renewed.secret).not.toBe(made.secret);
    expect(renewed.subscription.previous_secret_until).not.toBeNull();
  });

  it("deliver a test event that is no event, and a job's events to the receiver", () => {
    const { subscription } = seedSubscription();
    expect(hooks.ping(subscription.id)).toMatchObject({ delivered: true, status: 204 });
    expect(db.events(0, 500).items.some((event) => event.type.includes("ping"))).toBe(false);
    const test = db.world.db.deliveries.find((delivery) => delivery.kind === "ping");
    expect(refusal(() => hooks.redeliver(subscription.id, test?.id ?? ""))).toMatchObject({ status: 409, code: "wrong-state" });
    db.world.db.subscriptions[0] = { ...(db.world.db.subscriptions[0] as (typeof db.world.db.subscriptions)[number]) };
    const kept = db.world.db.subscriptions;
    const before = db.world.db.sink.length;
    // The road is walked in the same world: the subscription stays.
    const state = db.world.db;
    seedSubmittedKeeping(state.subscriptions, state.deliveries, state.sink);
    expect(kept).toHaveLength(1);
    expect(db.world.db.sink.length).toBeGreaterThan(before);
    expect(db.world.db.sink[0]).toMatchObject({ type: "de.fieldlink.job.submitted", signature_valid: true });
    expect(JSON.stringify(db.world.db.sink[0]?.body)).toContain("/result");
  });

  it("retry on the schedule and pause after the tenth failure", () => {
    const { subscription } = seedSubscription(true);
    const state = db.world.db;
    seedSubmittedKeeping(state.subscriptions, state.deliveries, state.sink);
    const first = hooks.deliveries(subscription.id, new URLSearchParams()).items.find((delivery) => delivery.type === "de.fieldlink.job.submitted");
    expect(first).toMatchObject({ state: "pending", attempts: 1, last_status: 500, last_error: { code: "status", label: "Antwort 500" } });
    for (let day = 0; day < 4; day += 1) db.advance(1, 0);
    const paused = hooks.one(subscription.id);
    expect(paused).toMatchObject({ state: "paused", paused: { reason: { code: "exhausted" } }, failed: 1 });
    // The oldest waiting delivery gave up first; with the subscription paused the others wait.
    const all = hooks.deliveries(subscription.id, new URLSearchParams({ limit: "500" })).items;
    const gaveUp = all.find((delivery) => delivery.state === "failed");
    expect(hooks.delivery(subscription.id, gaveUp?.id ?? "").tries.map((attempt) => attempt.number)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    expect(all.find((delivery) => delivery.id === first?.id)).toMatchObject({ state: "pending" });
    expect(db.inbox().items.find((item) => item.kind === "subscription-paused")).toMatchObject({ title: "Abo ‚Testempfänger‘ angehalten", subscription_id: subscription.id });
  });
});

/** Walk the road to a submitted job without emptying the subscriptions made before. */
function seedSubmittedKeeping(subscriptions: db.Db["subscriptions"], deliveries: db.Db["deliveries"], sink: db.Db["sink"]) {
  Object.assign(db.world.db, { subscriptions, deliveries, sink });
  return seedSubmitted();
}
