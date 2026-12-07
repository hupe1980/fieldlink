import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it } from "vitest";
import { clearResources } from "../lite/resource";
import * as db from "../mocks/db";
import { samplePhoto } from "../mocks/photos";
import { seedStarted, submission } from "../mocks/seed";
import { server } from "../mocks/node";
import * as mock from "../mocks/visit";
import { noteClock } from "./clock";
import { readDraft, setCapture } from "./draft";
import { allLocalPhotos, allWaiting, hasArrived, keepPhoto, localBlob, queueVisit } from "./kept";
import { finishVisit, flush, WaitRefused } from "./outbox";
import { entries, forgetNamespace, identify, resetStore } from "./store";

const JONAS = mock.monteurId("jonas-keller");
const offline = (on: boolean) => (on ? localStorage.setItem("fieldlink.mock.scenario", "offline") : localStorage.removeItem("fieldlink.mock.scenario"));

/** Jonas's phone with his link, a started visit, and the complete submission of it with one photo still on the phone. */
async function phone() {
  const seeded = seedStarted();
  localStorage.setItem("fieldlink.monteur", seeded.monteurKey);
  clearResources();
  await resetStore(JONAS);
  noteClock(mock.fieldHome(seeded.person).clock.now);
  const body = submission(seeded.person, seeded.visit.id, seeded.job.serial ?? "");
  const bytes = samplePhoto("neu-zaehler.jpg", 7) ?? new Uint8Array();
  const local = await keepPhoto(seeded.job.id, seeded.visit.id, new Blob([bytes], { type: "image/jpeg" }), {
    capture: "new-photo",
    bytes: bytes.length,
    width: 1600,
    height: 1200,
    sharpness: 412,
    brightness: 131,
    threshold: 100,
    sharp: true,
    upload: 2,
    may_keep: false,
  });
  body.captures["new-photo"] = { kind: "photo", digest: local.digest, kept: null };
  setCapture(seeded.visit.id, "marks", { kind: "choice", option: "intact" });
  return { ...seeded, body, local };
}

const results = () => Object.keys(db.world.db.results).length;
const photosOf = (visit: string) => db.world.db.photos.filter((photo) => photo.visit_id === visit);

beforeEach(() => offline(false));

describe("a visit finished without a connection", () => {
  it("is kept on the phone, survives a reload, and is sent once the connection returns: photo first, then the visit", async () => {
    const { job, visit, body, local } = await phone();
    offline(true);
    const wait = { visit: visit.id, job: job.id, label: "Zählerwechsel · Hauptstraße 12", kind: "submit" as const, body };
    expect(await finishVisit(wait, visit.started_at)).toBeNull();
    expect(allWaiting()).toMatchObject([{ visit: visit.id, state: "stored", refusal: null }]);
    expect(localBlob(local.digest)).not.toBeNull();

    // The page was closed: the store still has the visit and its photo.
    await identify("someone-else");
    await identify(JONAS);
    expect(allWaiting()).toHaveLength(1);
    expect(allLocalPhotos()).toHaveLength(1);

    offline(false);
    await flush();
    expect(allWaiting()).toEqual([]);
    expect(allLocalPhotos()).toEqual([]);
    expect(await entries("wait")).toEqual([]);
    expect(readDraft(visit.id).captures).toEqual({});
    expect(results()).toBe(1);
    expect(db.world.db.visits.find((row) => row.id === visit.id)).toMatchObject({ state: "submitted" });
    expect(db.world.db.visits.find((row) => row.id === visit.id)?.finished_at).toMatch(/^\d{4}-\d{2}-\d{2}T/);
    expect(hasArrived(job.id)).toBe(true);
  });

  it("sent again after an interruption arrives once, with each photo once", async () => {
    const { job, visit, body } = await phone();
    offline(true);
    await finishVisit({ visit: visit.id, job: job.id, label: "Zählerwechsel", kind: "submit", body }, visit.started_at);
    // The photo arrives; the service ends the visit, and its answer is lost on the way back.
    offline(false);
    const lost = db.world.db.visits.length;
    server.use(
      http.post(
        "*/api/v1/field/visits/:id/submit",
        async ({ request, params }) => {
          const person = mock.personOf(request.headers.get("authorization")?.replace("Bearer ", "") ?? "");
          mock.submit(person, String(params.id), (await request.json()) as Parameters<typeof mock.submit>[2]);
          return HttpResponse.error();
        },
        { once: true },
      ),
    );
    await flush();
    expect(allWaiting()).toMatchObject([{ state: "stored" }]);
    expect(JSON.stringify(allWaiting()[0]?.body)).not.toContain("local:");
    offline(false);
    for (let again = 0; again < 3; again += 1) await flush();
    expect(allWaiting()).toEqual([]);
    expect(results()).toBe(1);
    expect(db.world.db.visits).toHaveLength(lost);
    const held = photosOf(visit.id).map((photo) => `${photo.capture} ${photo.digest}`);
    expect(new Set(held).size).toBe(held.length);
  });

  it("that the service refuses waits for the Monteur, with the service's reason", async () => {
    const { job, visit, body } = await phone();
    delete body.captures["old-reading"];
    await expect(finishVisit({ visit: visit.id, job: job.id, label: "Zählerwechsel", kind: "submit", body }, visit.started_at)).rejects.toBeInstanceOf(WaitRefused);
    expect(allWaiting()).toMatchObject([{ state: "needs", refusal: { code: "not-complete" } }]);
    expect(allWaiting()[0]?.refusal?.sentences.join(" ")).toContain("Zählerstand");
    // The sender leaves it alone until the Monteur finishes it again.
    await flush();
    expect(allWaiting()).toHaveLength(1);
    expect(results()).toBe(0);
  });

  it("waits through a new link of the same Monteur and is sent under it, once", async () => {
    const { job, visit, body } = await phone();
    offline(true);
    await finishVisit({ visit: visit.id, job: job.id, label: "Zählerwechsel", kind: "submit", body }, visit.started_at);
    // The office makes a new link: the old one ends, and until the service names the new link's Monteur nothing is shown or sent.
    const renewed = mock.createMonteurLink("jonas-keller", location.origin).url.split("#")[1] ?? "";
    localStorage.setItem("fieldlink.monteur", renewed);
    await forgetNamespace();
    offline(false);
    await flush();
    expect(allWaiting()).toEqual([]);
    expect(results()).toBe(0);
    await identify(JONAS);
    expect(allWaiting()).toHaveLength(1);
    await flush();
    await flush();
    expect(allWaiting()).toEqual([]);
    expect(results()).toBe(1);
  });

  it("is neither shown nor sent under another person's link", async () => {
    const { job, visit, body } = await phone();
    offline(true);
    await queueVisit({ visit: visit.id, job: job.id, label: "Zählerwechsel", kind: "submit", body, finished_at: visit.started_at });
    await identify(mock.monteurId("kemal-aydin"));
    expect(allWaiting()).toEqual([]);
    expect(allLocalPhotos()).toEqual([]);
    offline(false);
    await flush();
    expect(results()).toBe(0);
    await identify(JONAS);
    expect(allWaiting()).toHaveLength(1);
  });
});
