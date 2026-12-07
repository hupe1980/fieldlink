// The screenshots the README and the site show, taken from a service in
// development mode and written to site/static/screenshots: the Desk, the firm's
// offer and workspace, the household's page and Einsatz on a phone, a job with its visit, Abnahme, a sealed
// statement with its lines, and the Akte:
//
//   SCREENSHOTS=1 npm run e2e -- screenshots
//
// Without SCREENSHOTS the test is skipped, so an ordinary run changes no file.
import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { assignHauptstrasse, devKey, offerPath, samplePhoto, settle, startOver } from "./support";

const OUT = "../site/static/screenshots";

// The development bar belongs to development mode, not to the product shown. The
// page's policy forbids injected style sheets, so the properties are set directly.
async function hideBar(page: Page) {
  // The bar loads after the page it sits on.
  await page.locator(".dev-bar").first().waitFor({ state: "attached" });
  // A page that has just taken its key out of the address draws its frame once more, and the bar with it.
  for (let pass = 0; pass < 2; pass += 1) {
    await page.evaluate(() => {
      for (const bar of document.querySelectorAll<HTMLElement>(".dev-bar")) bar.style.setProperty("display", "none", "important");
      document.documentElement.style.setProperty("--dev-bar", "0rem");
    });
    if (pass === 0) await page.waitForTimeout(400);
  }
}

test.skip(!process.env.SCREENSHOTS, "set SCREENSHOTS=1 to rewrite the screenshots");

for (const scheme of ["light", "dark"] as const) {
  test(`screenshots, ${scheme}`, async ({ browser }) => {
    const suffix = scheme === "dark" ? "-dark" : "";
    const desk = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2, colorScheme: scheme, locale: "de-DE" });
    const page = await desk.newPage();
    const shot = async (name: string) => {
      await settle(page);
      await hideBar(page);
      await page.screenshot({ path: `${OUT}/${name}${suffix}.png` });
    };

    await startOver(page);
    await page.goto("/desk/import");
    await page.getByRole("button", { name: "Beispielliste verwenden" }).click();
    await page.getByRole("button", { name: "Prüfen" }).click();
    await expect(page.getByRole("heading", { name: /37 von 40 Zeilen sind bereit/ })).toBeVisible();
    await shot("import-check");

    await page.getByRole("button", { name: /Aufträge importieren$/ }).click();
    await page.getByRole("heading", { name: /importiert\.$/ }).waitFor();
    await page.getByRole("link", { name: "Elektro Meier GmbH" }).click();
    await expect(page.getByRole("button", { name: "Abrufen" })).toBeVisible();
    await shot("paket");

    await page.getByRole("button", { name: "Abrufen" }).click();
    await expect(page.getByText(/^Abgerufen am/)).toBeVisible();
    const offer = await offerPath(page);

    const phone = await browser.newContext({ viewport: { width: 390, height: 780 }, deviceScaleFactor: 2, colorScheme: scheme, locale: "de-DE", storageState: await desk.storageState() });
    // The firm's page as it is outside development mode: without a clock there is no bar.
    await phone.route("**/api/v1/dev/clock", (route) =>
      route.fulfill({ status: 404, contentType: "application/problem+json", body: JSON.stringify({ type: "https://fieldlink.dev/problems/not-found", title: "Nicht gefunden", status: 404, code: "not-found", detail: "Das gibt es nicht." }) }),
    );
    const mobile = await phone.newPage();
    await mobile.goto(offer);
    await expect(mobile.getByRole("heading", { level: 1, name: "36 Zählerwechsel Strom" })).toBeVisible();
    await settle(mobile);
    await mobile.evaluate(() => document.documentElement.style.setProperty("--dev-bar", "0rem"));
    await mobile.screenshot({ path: `${OUT}/offer${suffix}.png` });

    // The firm takes the Paket; its office gives Jonas Keller Hauptstraße for today.
    await mobile.getByRole("button", { name: "Paket annehmen" }).click();
    await mobile.getByRole("alertdialog").getByRole("button", { name: "Annehmen" }).click();
    await expect(mobile.locator("#offer-outcome")).toContainText("Angenommen am");
    await phone.close();
    const monteur = await assignHauptstrasse(page);

    // Einsatz keeps development mode, whose sample scan and photos stand in for a meter;
    // only its line and its helpers are taken out of the picture.
    const pocket = await browser.newContext({ viewport: { width: 390, height: 780 }, deviceScaleFactor: 2, colorScheme: scheme, locale: "de-DE", permissions: ["camera"] });
    const field = await pocket.newPage();
    const snap = async (name: string) => {
      await settle(field);
      await field.locator(".dev-line").first().waitFor({ state: "attached" });
      await field.evaluate(() => {
        for (const helper of document.querySelectorAll<HTMLElement>(".dev-line, .e-second")) helper.style.setProperty("display", "none", "important");
        document.documentElement.style.setProperty("--dev-line", "0rem");
      });
      await field.screenshot({ path: `${OUT}/${name}${suffix}.png` });
      await field.evaluate(() => {
        for (const helper of document.querySelectorAll<HTMLElement>(".e-second")) helper.style.removeProperty("display");
      });
    };
    await field.goto(`/einsatz#${monteur}`);
    await field.getByRole("list", { name: /^Aufträge in Hauptstraße 12 · / }).getByRole("link").first().click();
    await field.getByRole("button", { name: "Besuch beginnen" }).click();
    await field.getByRole("link", { name: "Weiter" }).click();
    await field.getByRole("button", { name: "als Etikett" }).click();
    await expect(field.getByText("Passt zum Auftrag.")).toBeVisible();
    await field.getByRole("button", { name: "Weiter" }).click();
    const readings = async (value: string) => {
      const fields = field.getByLabel(/ in kWh$/);
      await expect(fields.first()).toBeVisible();
      for (const field of await fields.all()) await field.fill(value);
      await field.getByRole("button", { name: "Weiter" }).click();
    };
    await readings("45210,5");
    await expect(field.getByRole("heading", { level: 1, name: "Foto des alten Zählers" })).toBeVisible();
    await expect(field.getByRole("meter", { name: "Schärfe" })).toHaveAttribute("aria-valuetext", /von mindestens/, { timeout: 20_000 });
    await snap("einsatz-capture");
    await samplePhoto(field, "Alter Zähler", /^Scharf/);
    await field.getByRole("button", { name: "Weiter" }).click();
    await field.getByLabel("Zählernummer").fill("1ESY1160777001");
    await field.getByRole("button", { name: "Weiter" }).click();
    await readings("0");
    await samplePhoto(field, "Neuer Zähler", /^Scharf/);
    await field.getByRole("button", { name: "Weiter" }).click();
    await field.getByText("unversehrt").click();
    await field.getByRole("button", { name: "Weiter" }).click();
    await field.getByRole("button", { name: "Fertig" }).click();
    await expect(field.getByRole("heading", { level: 1, name: "Erledigt." })).toBeVisible();
    await snap("einsatz-done");
    await pocket.close();

    // The firm's workspace, by its link.
    await page.goto(`/f#${await devKey(page, "firm")}`);
    await expect(page.getByRole("heading", { level: 1, name: "Eure Aufträge" })).toBeVisible();
    await shot("firm-workspace");

    // The office gives a street to Jonas Keller and states the window agreed with the household.
    const street = page.getByRole("table", { name: "Straßen" }).getByRole("link").filter({ hasNotText: "Hauptstraße" }).first();
    const href = await street.getAttribute("href");
    await page.goto(`${href}?zuteilen=strasse`);
    const sheet = page.getByRole("dialog", { name: /zuteilen$/ });
    await sheet.getByRole("button", { name: /Wer\?/ }).click();
    await page.getByRole("option", { name: /^Jonas Keller/ }).click();
    await sheet.getByRole("checkbox", { name: "Mit dem Kunden vereinbart" }).check({ force: true });
    await sheet.getByRole("radio", { name: "Uhrzeit" }).check({ force: true });
    await sheet.getByLabel("von").fill("08:00");
    await sheet.getByLabel("bis").fill("10:00");
    // Focus leaves the time field, as after a click elsewhere in the sheet.
    await sheet.getByRole("heading").click();
    await shot("firm-assign");
    await page.keyboard.press("Escape");

    // The household's page on a phone: a window agreed for one job, the link from the Desk.
    const householdPath = await page.evaluate(async () => {
      const session = async (role: string) => ((await (await fetch(`/api/v1/dev/session?role=${role}`)).json()) as { token: string }).token;
      const desk = { authorization: `Bearer ${await session("coordinator")}`, "content-type": "application/json" };
      const firm = { authorization: `Bearer ${await session("firm")}`, "content-type": "application/json" };
      const placed = (await (await fetch("/api/v1/jobs?state=placed", { headers: desk })).json()) as { items: { id: string; street: string | null }[] };
      const job = placed.items.find((item) => item.street !== "Hauptstraße");
      if (!job) throw new Error("no placed job outside Hauptstraße");
      const now = ((await (await fetch("/api/v1/dev/clock")).json()) as { now: string }).now;
      const day = new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date(now));
      const agreed = { person: "jonas-keller", day, jobs: [job.id], agreed: { from: "08:00", until: "10:00" } };
      if (!(await fetch("/api/v1/firm/assignments", { method: "POST", headers: firm, body: JSON.stringify(agreed) })).ok) throw new Error("agreement refused");
      const link = (await (await fetch(`/api/v1/jobs/${job.id}/household-link`, { method: "POST", headers: desk, body: "{}" })).json()) as { url: string };
      return new URL(link.url).pathname;
    });
    const home = await browser.newContext({ viewport: { width: 390, height: 780 }, deviceScaleFactor: 2, colorScheme: scheme, locale: "de-DE" });
    await home.route("**/api/v1/dev/clock", (route) =>
      route.fulfill({ status: 404, contentType: "application/problem+json", body: JSON.stringify({ type: "https://fieldlink.dev/problems/not-found", title: "Nicht gefunden", status: 404, code: "not-found", detail: "Das gibt es nicht." }) }),
    );
    const household = await home.newPage();
    await household.goto(householdPath);
    await expect(household.locator(".slot")).toContainText(/bis 10/);
    await settle(household);
    await household.evaluate(() => document.documentElement.style.setProperty("--dev-bar", "0rem"));
    await household.screenshot({ path: `${OUT}/termin${suffix}.png` });
    await home.close();

    // The coordinator's page of the job, at the visit and what it recorded.
    await page.goto("/desk/auftraege?state=submitted");
    await page.getByRole("row").nth(1).click();
    await expect(page.getByRole("heading", { level: 1, name: /^Auftrag / })).toBeVisible();
    const visits = page.getByRole("heading", { name: "Besuche" });
    await expect(visits).toBeVisible();
    await expect(page.locator("main img").first()).toBeVisible();
    await page.waitForFunction(() => [...document.querySelectorAll<HTMLImageElement>("main img")].every((img) => img.complete && img.naturalWidth > 0));
    await visits.evaluate((heading) => heading.scrollIntoView({ block: "start" }));
    await shot("job-visit");

    // The submitted job waits for acceptance; then the clock runs past its date and the statement's review days.
    await page.goto("/desk/abnahme");
    await expect(page.getByRole("heading", { level: 1, name: "Abnahme" })).toBeVisible();
    await expect(page.getByText(/noch \d+ Arbeitstage/).first()).toBeVisible();
    await shot("abnahme");
    const played = await page.request.post("/api/v1/dev/play", { data: { until: "sealed" } });
    const report = (await played.json()) as { job_id: string; statement_id: string };
    await page.goto(`/desk/abrechnung/${report.statement_id}`);
    await expect(page.getByText(/^Abgeschlossen am /)).toBeVisible();
    await shot("statement");
    await page.goto(`/desk/auftraege/${report.job_id}/akte`);
    await expect(page.getByRole("heading", { level: 1, name: /^Akte / })).toBeVisible();
    await shot("akte");
    await desk.close();
  });
}
