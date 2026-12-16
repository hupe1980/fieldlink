// The household's appointment page against a service in development mode: the Desk
// mints a link, the household on a 360 px phone sees no personal data and wishes
// other days by keyboard, the firm's office sees the wish, and a new link ends the old.
import { expect, test, type APIRequestContext } from "@playwright/test";
import type { Schemas } from "../src/api/client";
import { DESK, devKey, expectAccessible, expectSmallMark, expectNoSidewaysScroll, PHONE, settle, tabTo, takePackage, watch } from "./support";

test.setTimeout(180_000);

async function firstPlaced(request: APIRequestContext): Promise<Schemas["JobListItem"]> {
  const session = (await (await request.get("/api/v1/dev/session?role=coordinator")).json()) as Schemas["DevSession"];
  const response = await request.get("/api/v1/jobs?state=placed", { headers: { authorization: `Bearer ${session.token}` } });
  await expect(response).toBeOK();
  const [job] = ((await response.json()) as Schemas["JobList"]).items;
  if (!job) throw new Error("no placed job after the Paket was taken");
  return job;
}

test("a household link from the Desk, a wish by keyboard on a phone, seen by the firm", async ({ page, request }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await takePackage(page);
  const job = await firstPlaced(request);

  // The Desk mints the link and shows it once.
  await page.goto(`/desk/auftraege/${job.id}`);
  const card = page.getByRole("region", { name: "Terminseite des Haushalts" });
  await card.getByRole("button", { name: "Termin-Link erstellen" }).click();
  const url = (await card.locator("code").textContent()) ?? "";
  expect(url).toMatch(/\/t\/[A-Za-z0-9_-]{43}$/);
  await expectAccessible(page, "Desk, household link");
  const path = new URL(url).pathname;

  // The household's page on a phone: the plan, no name, no address, no meter.
  await page.setViewportSize(PHONE);
  await page.goto(path);
  await expect(page.getByRole("heading", { level: 1 })).toContainText("Noch kein Termin");
  await expect(page.getByText("Elektro Meier GmbH meldet sich bei Ihnen")).toBeVisible(); // anrede: sie
  const shown = (await page.locator("body").textContent()) ?? "";
  for (const personal of [job.customer_name, job.serial, job.street, job.reference].filter(Boolean)) expect(shown).not.toContain(personal);
  await expectNoSidewaysScroll(page);
  await expectSmallMark(page);
  await expectAccessible(page, "household page, no day yet");

  // A wish by keyboard: two days and the afternoon.
  const days = page.locator("#wish-days input[type=checkbox]");
  await tabTo(page, days.first());
  await page.keyboard.press("Space");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Space");
  // A radio group takes Tab at its checked option, the arrows choose within it.
  await tabTo(page, page.getByRole("radio", { checked: true }));
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("radio", { name: "nachmittags" })).toBeChecked();
  await tabTo(page, page.getByRole("button", { name: "Wunsch senden" }));
  await page.keyboard.press("Enter");
  await expect(page.locator("#wish-sent")).toBeFocused();
  await expect(page.locator("#wish-sent")).toContainText("nachmittags");
  await expectAccessible(page, "household page, wish sent");

  // The firm's office sees the wish on the job.
  await page.setViewportSize(DESK);
  await page.goto(`/f#${await devKey(page, "firm")}`);
  await settle(page);
  await expect(page.getByRole("table", { name: "Straßen" })).toContainText("1 Haushalt wünscht anderen Tag");

  // The Desk sees it too; a new link ends the one the household has.
  await page.goto(`/desk/auftraege/${job.id}`);
  await expect(card).toContainText("Der Haushalt wünscht:");
  await card.getByRole("button", { name: "Neuen Termin-Link erstellen" }).click();
  await expect(card.locator("code")).toBeVisible();
  await page.goto(path);
  await expect(page.getByRole("heading", { level: 1, name: "Dieser Link gilt nicht mehr." })).toBeVisible();
  await expectAccessible(page, "household page, ended link");
  watched.assertClean();
});

test("a street announced in writing, its Ersatztermin taken by keyboard on a phone", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await takePackage(page);

  // The firm's office announces a street two weeks ahead, with one place on another day.
  const firmKey = await devKey(page, "firm");
  await page.goto(`/f#${firmKey}`);
  await settle(page);
  await page.getByRole("link", { name: "Monteure" }).click();
  await page.getByRole("button", { name: "Link erzeugen für Jonas Keller" }).click();
  await expect(page.getByRole("dialog", { name: "Link für Jonas Keller" })).toBeVisible();
  await page.goto("/f");
  await settle(page);
  const street = page.getByRole("table", { name: "Straßen" }).getByRole("link").filter({ hasNotText: "Hauptstraße" }).first();
  const href = (await street.getAttribute("href")) ?? "";
  await page.goto(href);
  const first = page.getByRole("link", { name: /^Auftrag .* ansehen$/ }).first();
  const jobId = new URL((await first.getAttribute("href")) ?? "", page.url()).searchParams.get("auftrag") ?? "";
  expect(jobId).not.toBe("");
  await page.goto(`${href}?zuteilen=strasse`);
  const sheet = page.getByRole("dialog", { name: /zuteilen$/ });
  await sheet.getByRole("button", { name: /Wer\?/ }).click();
  await page.getByRole("option", { name: /^Jonas Keller/ }).click();
  await sheet.getByRole("radio", { name: "Schriftlich angekündigt" }).check({ force: true });
  const day = await sheet.getByLabel("Wann?").inputValue();
  const other = new Date(Date.parse(`${day}T00:00:00Z`) + 7 * 86_400_000).toISOString().slice(0, 10);
  await sheet.getByLabel("Ersatztag", { exact: true }).fill(other);
  await expectAccessible(page, "firm, announcement");
  await sheet.getByRole("button", { name: "Zuteilen" }).click();
  await expect(page.locator("#firm-result")).toContainText("schriftlich angekündigt");

  // The Desk mints the household's link.
  await page.goto(`/desk/auftraege/${jobId}`);
  await expect(page.getByText("Schriftlich angekündigt", { exact: true }).first()).toBeVisible();
  const card = page.getByRole("region", { name: "Terminseite des Haushalts" });
  await card.getByRole("button", { name: "Termin-Link erstellen" }).click();
  const path = new URL((await card.locator("code").textContent()) ?? "").pathname;

  // On a phone, by keyboard alone: the Ersatztermin becomes the household's day.
  await page.setViewportSize(PHONE);
  await page.goto(path);
  const alternative = page.getByRole("region", { name: "Ersatztermin" });
  await expect(alternative).toBeVisible();
  await expectAccessible(page, "household page, Ersatztermin offered");
  await tabTo(page, alternative.getByRole("button", { name: "Ersatztermin nehmen" }));
  await page.keyboard.press("Enter");
  await expect(page.locator("#termin-day")).toBeFocused();
  await expect(page.getByText("Sie haben den Ersatztermin genommen.")).toBeVisible(); // anrede: sie
  await expect(alternative).toHaveCount(0);
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "household page, Ersatztermin taken");
  watched.assertClean();
});
