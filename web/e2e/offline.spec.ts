// The offline round against a service in development mode: a visit begun at the
// door is finished in a cellar without the service, kept on the phone across a
// reload without any network, hidden from another person's link on the same
// phone, and sent exactly once when the connection returns. The service worker
// keeps Einsatz's files and nothing of the interface.
import { expect, test, type Page } from "@playwright/test";
import { assignHauptstrasse, devKey, expectAccessible, PHONE, samplePhoto, takePackage, watch } from "./support";

test.setTimeout(180_000);

const FIELD_API = "**/api/v1/field/**";

/** The service cannot be reached from Einsatz: every request to its interface fails as a dead cellar makes it fail. */
const cellar = (page: Page) => page.route(FIELD_API, (route) => route.abort("internetdisconnected"));

/** Every register of the job's meter, then on. */
async function readings(page: Page, value: string) {
  await expect(page.getByRole("heading", { level: 1, name: "Zählerstand" })).toBeVisible();
  for (const field of await page.getByRole("textbox", { name: / in kWh$/ }).all()) await field.fill(value);
  await page.getByRole("button", { name: "Weiter" }).click();
}

/** How many results the service holds for a job, read as the coordinator. */
async function submittedVisits(page: Page, reference: string): Promise<number> {
  return page.evaluate(async (wanted) => {
    const token = ((await (await fetch("/api/v1/dev/session?role=coordinator")).json()) as { token: string }).token;
    const headers = { authorization: `Bearer ${token}` };
    const jobs = (await (await fetch(`/api/v1/jobs?q=${wanted}`, { headers })).json()) as { items: { id: string; reference: string }[] };
    const job = jobs.items.find((item) => item.reference === wanted);
    if (!job) return -1;
    const detail = (await (await fetch(`/api/v1/jobs/${job.id}`, { headers })).json()) as { visits: { state: string; finished_at: string | null }[] };
    return detail.visits.filter((visit) => visit.state === "submitted" && visit.finished_at).length;
  }, reference);
}

test("a visit begun at the door is finished in the cellar, survives a reload without network, and arrives once", async ({ page, context }) => {
  const watched = watch(page);
  await takePackage(page);
  const jonas = await assignHauptstrasse(page);
  const kemal = await devKey(page, "monteur", "kemal-aydin");

  // At the door: the day, the worker installed, the visit begun with the service.
  await page.setViewportSize(PHONE);
  await page.goto(`/einsatz#${jonas}`);
  await expect(page.getByRole("heading", { level: 1, name: "Dein Tag" })).toBeVisible();
  await page.waitForFunction(() => navigator.serviceWorker.controller !== null, null, { timeout: 20_000 });
  const building = page.getByRole("list", { name: /^Aufträge in Hauptstraße 12/ });
  await building.getByRole("link").first().click();
  await expect(page.getByRole("heading", { level: 1, name: "Zählerwechsel Strom" })).toBeVisible();
  const reference = ((await page.getByText(/^Auftrag \S+$/).textContent()) ?? "").replace("Auftrag ", "");
  await page.getByRole("button", { name: "Besuch beginnen" }).click();
  await expect(page.getByText("Es fehlt noch:")).toBeVisible();

  // In the cellar: everything after the start without the service.
  await cellar(page);
  await page.getByRole("link", { name: "Weiter" }).click();
  await page.getByRole("button", { name: "als Etikett" }).click();
  await page.getByRole("button", { name: "Weiter" }).click();
  await readings(page, "45210,5");
  await samplePhoto(page, "Alter Zähler", /^Scharf \([\d.]+\)\.$/);
  await expect(page.getByText("Auf diesem Gerät gespeichert; es wird gesendet, sobald Verbindung besteht.")).toBeVisible();
  await expectAccessible(page, "Einsatz, photo kept on the phone");
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByLabel("Zählernummer").fill("1ESY1160777001");
  await page.getByRole("button", { name: "Weiter" }).click();
  await readings(page, "0");
  await samplePhoto(page, "Neuer Zähler", /^Scharf \([\d.]+\)\.$/);
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByText("unversehrt").click();
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByRole("button", { name: "Fertig" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Auf diesem Gerät gespeichert" })).toBeVisible();
  await expectAccessible(page, "Einsatz, visit kept on the phone");
  await page.unroute(FIELD_API);
  expect(await submittedVisits(page, reference)).toBe(0);

  // No network at all: the installed Einsatz opens from the worker with the day as read.
  await context.setOffline(true);
  const opened = Date.now();
  await page.goto("/einsatz");
  await expect(page.getByRole("heading", { level: 1, name: "Dein Tag" })).toBeVisible();
  expect(Date.now() - opened).toBeLessThan(2_000);
  await expect(page.getByText(/^Keine Verbindung\. Du siehst den Stand von \d{2}:\d{2} Uhr\.$/)).toBeVisible();
  await expect(page.getByText("1 Einsatz wartet auf diesem Gerät aufs Senden.")).toBeVisible();
  await expectAccessible(page, "Einsatz, opened without network");

  // The worker keeps Einsatz's files and no answer of the interface.
  const kept = await page.evaluate(async () => (await Promise.all((await caches.keys()).map(async (name) => (await (await caches.open(name)).keys()).map((request) => new URL(request.url).pathname)))).flat());
  expect(kept).toContain("/einsatz");
  expect(kept.some((path) => path.startsWith("/assets/"))).toBe(true);
  expect(kept.filter((path) => path.startsWith("/api/"))).toEqual([]);

  // Another person's link on the same phone sees nothing of it and sends nothing.
  await context.setOffline(false);
  await page.goto(`/einsatz#${kemal}`);
  await expect(page.getByText("Hallo Kemal")).toBeVisible();
  await expect(page.getByText(/wartet auf diesem Gerät/)).toHaveCount(0);
  await page.waitForTimeout(1_000);
  expect(await submittedVisits(page, reference)).toBe(0);

  // His own link again, with a connection: sent by itself, once.
  await page.goto(`/einsatz#${jonas}`);
  await expect(page.getByText("Hallo Jonas")).toBeVisible();
  await expect.poll(() => submittedVisits(page, reference), { timeout: 15_000 }).toBe(1);
  await expect(page.getByText(/wartet auf diesem Gerät/)).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole("heading", { level: 1, name: "Dein Tag" })).toBeVisible();
  await page.waitForTimeout(1_000);
  expect(await submittedVisits(page, reference)).toBe(1);
  watched.assertClean();
});
