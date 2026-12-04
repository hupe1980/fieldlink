// Acceptance, the week's statement and the Akte against a service in development
// mode with a fresh database: the start page's last three steps, Abnahme with an
// objection and the firm's rework, a line objection and its answer, sealing, the
// paid day, the Akte and its download; axe on every new screen in both schemes at
// 360 px and on a desk, and the keyboard through Abnahme, a statement and the Akte.
import { expect, test, type Page } from "@playwright/test";
import { DESK, expectAccessible, expectNoSidewaysScroll, PHONE, settle, startOver, tabTo, watch } from "./support";
import { asFirm, play, serviceDay, token } from "./money";

/** Both widths, both schemes. */
async function everywhere(page: Page, name: string) {
  for (const size of [PHONE, DESK]) {
    await page.setViewportSize(size);
    await expectAccessible(page, `${name} at ${size.width} px`);
    if (size === PHONE) await expectNoSidewaysScroll(page);
  }
}

test("the start page plays to the Akte, which downloads by keyboard", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await startOver(page);
  const submitted = await play(page, "submitted");
  const coordinator = await token(page, "coordinator");
  const jobs = (await (await page.request.get("/api/v1/packages", { headers: { authorization: `Bearer ${coordinator}` } })).json()) as { items: { id: string }[] };
  // The start page remembers the road per tab; the first ten steps are done by the play route.
  const road = {
    arrival: "played",
    check: { ready: 37, total: 40, refused: 3 },
    imported: { created: 37, packages: 1, package: jobs.items[0]?.id ?? "" },
    calledOff: { due: "2026-11-26" },
    mail: { subject: "", offerPath: "/" },
    taken: true,
    back: { count: 36 },
    subscription: { id: "played", delivered: true, status: 200, error: null },
    assigned: { count: 1, name: "Jonas Keller" },
    submitted: { job: submitted.job_id, reference: submitted.reference },
    result: { type: "de.fieldlink.job.submitted", subject: submitted.reference },
  };
  await page.addInitScript((value) => sessionStorage.setItem("fieldlink.road", value), JSON.stringify(road));
  await page.goto("/dev");
  await page.getByRole("button", { name: "Uhr bis nach der Frist vorstellen" }).click();
  await expect(page.getByText(/gilt seit dem \d\d\.\d\d\.\d{4} als abgenommen: Die Frist lief ohne Mangel ab\./)).toBeVisible();
  await expect(page.getByText(/fieldlink play --until accepted --server/)).toBeVisible();
  await page.getByRole("button", { name: "Uhr bis nach den Prüftagen vorstellen" }).click();
  await expect(page.getByText(/^Abrechnung KW \d+\/\d{4} für Elektro Meier GmbH abgeschlossen: 1 Posten, 38,50 €/)).toBeVisible();
  await expect(page.getByRole("link", { name: "Abrechnung ansehen" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Als Firma ansehen" })).toBeVisible();
  await expectAccessible(page, "start page after step 12");
  await page.getByRole("button", { name: "Akte öffnen", exact: true }).click();

  await expect(page.getByRole("heading", { level: 1, name: `Akte ${submitted.reference}` })).toBeFocused();
  for (const question of ["Durfte er?", "Erledigt?", "Was ist geschuldet?"]) await expect(page.locator(".record-answer", { hasText: question })).toContainText("Ja");
  await expect(page.getByText("Entwicklungsschlüssel").first()).toBeVisible();
  await everywhere(page, "Akte");

  await page.setViewportSize(DESK);
  const download = page.getByRole("button", { name: "Akte herunterladen (ZIP)" });
  await tabTo(page, download);
  const saved = page.waitForEvent("download");
  await page.keyboard.press("Enter");
  expect((await saved).suggestedFilename()).toMatch(new RegExp(`^akte-${submitted.reference}-\\d{4}-\\d{2}-\\d{2}\\.zip$`));
  const copy = page.getByRole("button", { name: /^Kopieren: Prüfsumme KW/ });
  await tabTo(page, copy);
  watched.assertClean();
});

test("Abnahme by keyboard, an objection, and the firm's rework", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await startOver(page);
  const submitted = await play(page, "submitted");

  await page.goto("/desk/abnahme");
  await expect(page.getByRole("heading", { level: 1, name: "Abnahme" })).toBeVisible();
  const row = page.getByRole("row", { name: new RegExp(submitted.reference ?? "PM") });
  await expect(row).toContainText("noch 11 Arbeitstage");
  await expect(page.getByText(/^1 Auftrag wartet auf Abnahme, \d+ davon vorgemerkt\./)).toBeVisible();
  await everywhere(page, "Abnahme");

  await page.setViewportSize(DESK);
  const pick = page.getByRole("checkbox", { name: `${submitted.reference} auswählen` });
  await tabTo(page, pick);
  await page.keyboard.press("Space");
  await expect(page.getByText("1 ausgewählt")).toBeVisible();
  await expect(page).toHaveURL(/auswahl=/);
  await tabTo(page, page.getByRole("group", { name: "Auswahl" }).getByRole("button", { name: "Abnehmen" }));
  await page.keyboard.press("Enter");
  const confirm = page.getByRole("alertdialog", { name: "1 Auftrag abnehmen?" });
  await expect(confirm).toBeVisible();
  await expectAccessible(page, "Abnahme, confirming");
  await page.keyboard.press("Escape");
  await expect(confirm).toBeHidden();

  await row.getByRole("link", { name: `Mangel melden für ${submitted.reference}` }).click();
  const sheet = page.getByRole("dialog", { name: "Mangel melden" });
  await sheet.getByRole("button", { name: "Zurückgeben" }).click();
  await expect(sheet.getByText("Bitte mindestens einen Mangel nennen.")).toBeVisible();
  await sheet.getByText("Zählernummer stimmt nicht").click();
  await sheet.getByRole("textbox", { name: "Beschreibung" }).fill("Das Foto zeigt einen anderen Zähler.");
  await expectAccessible(page, "Mangel melden");
  await sheet.getByRole("button", { name: "Zurückgeben" }).click();
  await expect(page.getByText(/^Zurückgegeben am \d\d\.\d\d\.\d{4}: Zählernummer stimmt nicht\.$/)).toBeVisible();
  await everywhere(page, "a returned job");

  await page.setViewportSize(PHONE);
  await asFirm(page, "/f/strasse/48143/Hauptstraße");
  await expect(page.getByText("Nacharbeit").first()).toBeVisible();
  await expectAccessible(page, "the firm's street with rework");
  watched.assertClean();
});

test("a line objection and its answer, sealing, the paid day, by keyboard through the statement", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await startOver(page);
  const accepted = await play(page, "accepted");
  const statement = accepted.statement_id ?? "";

  await asFirm(page, "/f/abrechnung");
  await expect(page.getByRole("heading", { level: 1, name: "Eure Abrechnungen" })).toBeVisible();
  await everywhere(page, "the firm's statements");
  await page.setViewportSize(DESK);
  await page.getByRole("link", { name: /^KW \d+\/\d{4}$/ }).first().click();
  await expect(page.getByText(/^Vorläufig: 1 Posten, 38,50 €\. Wird am \d\d\.\d\d\.\d{4} abgeschlossen\.$/)).toBeVisible();
  await expect(page.getByRole("button", { name: "CSV herunterladen" })).toHaveCount(0);
  await everywhere(page, "the firm's statement");
  await page.setViewportSize(DESK);
  await page.getByRole("link", { name: /^Widersprechen: PM-/ }).click();
  const sheet = page.getByRole("dialog", { name: /^Widerspruch zu PM-/ });
  await sheet.getByText("Preis stimmt nicht").click();
  await expectAccessible(page, "the firm's objection");
  await sheet.getByRole("button", { name: "Widerspruch senden" }).click();
  await expect(page.getByText(/^Widersprochen am/)).toBeVisible();

  await page.goto("/desk");
  const row = page.getByRole("listitem").filter({ hasText: /^.*Widerspruch von Elektro Meier GmbH · KW \d+\/\d{4}/ });
  await expect(row).toContainText("Preis stimmt nicht.");
  await row.getByRole("link", { name: "Ansehen" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /^Abrechnung KW \d+\/\d{4} · Elektro Meier GmbH$/ })).toBeVisible();
  await everywhere(page, "the Desk's statement");
  await page.setViewportSize(DESK);
  const why = page.getByRole("link", { name: /^Warum\? PM-/ });
  await tabTo(page, why);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog", { name: "Warum 38,50 €?" })).toBeVisible();
  await expectAccessible(page, "Warum?");
  await page.keyboard.press("Escape");
  await page.getByRole("link", { name: /^Antworten: Preis stimmt nicht/ }).click();
  await page.getByRole("dialog", { name: "Antwort" }).getByRole("textbox", { name: "Antwort" }).fill("Der Rahmenvertrag nennt 38,50 €.");
  await page.getByRole("button", { name: "Antwort senden" }).click();
  await expect(page.getByText("Der Rahmenvertrag nennt 38,50 €.")).toBeVisible();

  const sealed = await play(page, "sealed");
  expect(sealed.statement_id).toBe(statement);
  await page.goto(`/desk/abrechnung/${statement}`);
  await expect(page.getByText(/^Abgeschlossen am \d\d\.\d\d\.\d{4}: 1 Posten, 38,50 €, zahlbar bis/)).toBeVisible();
  await expect(page.getByText(/keine Rechnung und keine Gutschrift/)).toBeVisible();
  await expect(page.getByText("Der Rahmenvertrag nennt 38,50 €.")).toBeVisible();
  await everywhere(page, "a sealed statement");
  await page.setViewportSize(DESK);
  await page.getByRole("link", { name: "Als bezahlt eintragen" }).click();
  const paid = page.getByRole("dialog", { name: "Als bezahlt eintragen" });
  await expectAccessible(page, "Als bezahlt eintragen");
  await paid.getByLabel("Bezahlt am").fill(await serviceDay(page));
  await paid.getByRole("button", { name: "Eintragen" }).click();
  await expect(page.locator("#statement-result")).toHaveText(/^Als bezahlt am \d\d\.\d\d\.\d{4} eingetragen\.$/);

  await asFirm(page, `/f/abrechnung/${statement}`);
  await expect(page.getByText(/Bezahlt am \d\d\.\d\d\.\d{4}\./)).toBeVisible();
  await expect(page.getByText("Der Rahmenvertrag nennt 38,50 €.")).toBeVisible();
  await settle(page);
  watched.assertClean();
});
