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
