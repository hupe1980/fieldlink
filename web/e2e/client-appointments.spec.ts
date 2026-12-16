// A client-owned appointment against a service in development mode: the household wishes
// a day, the Desk (the Auftraggeber's office) confirms a window by keyboard alone, and the
// household's page shows the confirmed Stand.
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test, type APIResponse } from "@playwright/test";
import type { Schemas } from "../src/api/lite";
import { DESK, expectAccessible, expectNoSidewaysScroll, PHONE, settle, startOver, tabTo, watch } from "./support";

test.setTimeout(180_000);

async function body<T>(response: APIResponse): Promise<T> {
  await expect(response).toBeOK();
  return response.json() as Promise<T>;
}

test("the Desk answers a household's wish for a client-owned repair by keyboard alone", async ({ page, request, baseURL }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await startOver(page);

  // A telco repair arrives and the firm takes its Paket.
  const session = await body<Schemas["DevSession"]>(await request.get("/api/v1/dev/session?role=coordinator"));
  const desk = { authorization: `Bearer ${session.token}` };
  const doc = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../examples/field-work/telco-repair.json"), "utf8")) as Schemas["JobDocument"];
  const reference = `Client-${randomUUID().slice(0, 8)}`;
  const dry = await body<Schemas["ArrivalResult"]>(await request.post("/api/v1/jobs?dry_run=true", { headers: desk, data: { documents: [{ ...doc, reference }] } }));
  test.skip(dry.rows[0]?.faults.some((fault) => fault.code === "unknown-job-type") ?? false, "The running service uses the meter-only catalogue.");
  const imported = await body<Schemas["ArrivalResult"]>(await request.post("/api/v1/jobs", { headers: desk, data: { documents: [{ ...doc, reference }] } }));
  const [pkg] = imported.packages ?? [];
  if (!pkg) throw new Error("no Paket proposed");
  await expect(await request.post(`/api/v1/packages/${pkg.id}/call-off`, { headers: desk })).toBeOK();
  const mail = await body<Schemas["MailList"]>(await request.get("/api/v1/dev/mail"));
  const message = await body<Schemas["Mail"]>(await request.get(`/api/v1/dev/mail/${mail.items[0]?.id}`));
  const key = new URL(message.links[0] ?? "").pathname.split("/").at(-1);
  await expect(await request.post(`/api/v1/offers/${key}/take`, { headers: { origin: new URL(baseURL ?? "").origin }, data: {} })).toBeOK();
  const found = await body<Schemas["JobList"]>(await request.get("/api/v1/jobs", { params: { reference }, headers: desk }));
  const job = found.items.find((item) => item.reference === reference);
  if (!job) throw new Error(`missing job ${reference}`);

  // The Desk mints the household's link.
  await page.goto(`/desk/auftraege/${job.id}`);
  const appointment = page.getByRole("region", { name: "Termin mit dem Kunden" });
  await expect(appointment).toContainText("Noch kein Termin bestätigt.");
  const link = page.getByRole("region", { name: "Terminseite des Haushalts" });
  await link.getByRole("button", { name: "Termin-Link erstellen" }).click();
  const path = new URL((await link.locator("code").textContent()) ?? "").pathname;

  // On a phone the household learns who books the day, and wishes one.
  await page.setViewportSize(PHONE);
  await page.goto(path);
  await expect(page.getByText(/meldet sich bei Ihnen und vereinbart einen Termin/)).toBeVisible(); // anrede: sie
  const days = page.locator("#wish-days input[type=checkbox]");
  await tabTo(page, days.first());
  await page.keyboard.press("Space");
  await tabTo(page, page.getByRole("button", { name: "Wunsch senden" }));
  await page.keyboard.press("Enter");
  await expect(page.locator("#wish-sent")).toBeFocused();
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "household page, client-owned wish");

  // The Desk answers by keyboard alone: the wished day is prefilled, a window is required.
  await page.setViewportSize(DESK);
  await page.goto(`/desk/auftraege/${job.id}`);
  await settle(page);
  await expect(appointment).toContainText("Der Haushalt wünscht:");
  await tabTo(page, appointment.getByRole("button", { name: "Termin bestätigen" }));
  await page.keyboard.press("Enter");
  const sheet = page.getByRole("dialog", { name: "Termin bestätigen" });
  await expect(sheet).toContainText("nur ein Zeitfenster");
  await expect(sheet).toContainText("Stand 1");
  await expectAccessible(page, "Desk, confirm the client's appointment");
  await tabTo(page, sheet.getByRole("button", { name: "Termin bestätigen" }));
  await page.keyboard.press("Enter");
  await expect(sheet).not.toBeVisible();
  await expect(appointment).toContainText("Stand 1");
  await expect(appointment).not.toContainText("Der Haushalt wünscht:");
  await expect(page.getByText("Vom Auftraggeber bestätigt").first()).toBeVisible();

  // The household sees the confirmed window and who agreed it.
  await page.setViewportSize(PHONE);
  await page.goto(path);
  await expect(page.getByText(/hat diesen Termin mit Ihnen vereinbart/)).toBeVisible(); // anrede: sie
  await expect(page.getByRole("main")).toContainText(/08:00.*10:00/);
  watched.assertClean();
});
