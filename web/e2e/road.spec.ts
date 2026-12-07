// The road of a job against a service in development mode: the six steps of the start
// page, the Desk by keyboard, the offer on a small phone, and axe on every screen.
import { expect, test } from "@playwright/test";
import { expectAccessible, expectNoSidewaysScroll, expectSmallMark, importAndCallOff, offerPath, settle, startOver, step, tabTo, watch } from "./support";

const PHONE = { width: 360, height: 640 };
const DESK = { width: 1280, height: 800 };

test("the six steps of the start page, with the offer answered on a 360 px phone", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await startOver(page);
  await expectAccessible(page, "start page");

  await step(page, "Beispielliste prüfen", /37 von 40 Zeilen bereit, 3 abgelehnt/);
  await step(page, "Importieren", /37 Aufträge importiert, 1 Paket vorgeschlagen/);
  await step(page, "Paket abrufen", /Abgerufen, Antwort bis 26\.11\.2026/);
  await expect(page.getByText(/fieldlink job import .* --dry-run/)).toBeVisible();
  await expectAccessible(page, "start page after three steps");

  await page.getByRole("button", { name: "E-Mail lesen" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Postausgang" })).toBeVisible();
  const mail = page.locator("pre.mail-text");
  await expect(mail).toContainText("36 Zählerwechsel");
  await expect(mail).toContainText("Antwort bis Do, 26.11.2026");
  await expect(mail).not.toContainText(/Albers|1ESY|PM-47/);
  await expect(page.frameLocator("iframe").getByRole("link", { name: "Paket ansehen und antworten" })).toBeVisible();
  await expectAccessible(page, "outbox");

  await page.goto("/dev");
  await expect(page.getByText(/^Gelesen:/)).toBeVisible();
  await page.setViewportSize(PHONE);
  await page.getByRole("button", { name: "Als Firma annehmen" }).click();

  // The offer, before an answer.
  await expect(page.getByRole("heading", { level: 1, name: "36 Zählerwechsel Strom" })).toBeVisible();
  await expect(page.getByText("Stadtwerke Musterstadt")).toBeVisible();
  await expect(page.getByText("48143–48151 · bis 31.01.2027")).toBeVisible();
  await expect(page.getByText("38,50 €")).toBeVisible();
  await expect(page.getByText("Zahlung 14 Tage nach der Wochenabrechnung")).toBeVisible();
  await expect(page.getByText("Antwort bis Do, 26.11.2026")).toBeVisible();
  await expect(page.getByRole("main")).not.toContainText(/Albers|1ESY|Zähler \d/);
  await expectNoSidewaysScroll(page);

  const take = page.getByRole("button", { name: "Paket annehmen" });
  const cannot = page.getByRole("button", { name: "Schaffen wir nicht" });
  await expect(take).toBeInViewport({ ratio: 1 });
  const takeBox = (await take.boundingBox())!;
  expect(takeBox.height).toBeGreaterThanOrEqual(48);
  expect(takeBox.width).toBeGreaterThanOrEqual(300);
  await page.getByRole("button", { name: /^Alle \d+ Straßen zeigen$/ }).click();
  await expect(page.getByText("Am Stadtgraben")).toBeVisible();
  // The list takes the focus a frame later and scrolls to itself; measure after that.
  await expect(page.locator("#offer-streets")).toBeFocused();
  await expectNoSidewaysScroll(page);
  // „Schaffen wir nicht" ends the content; the answer at the thumb is below it, never over it.
  expect(await page.locator(".offer-body").evaluate((body) => getComputedStyle(body).paddingInlineStart)).not.toBe("0px");
  await page.locator(".offer-body").evaluate((body) => body.scrollTo(0, body.scrollHeight));
  const [primary, secondary] = [(await take.boundingBox())!, (await cannot.boundingBox())!];
  expect(primary.y - (secondary.y + secondary.height), "the two answers are well apart").toBeGreaterThanOrEqual(48);
  await expectSmallMark(page);
  await expectAccessible(page, "offer");

  // „Schaffen wir nicht" asks first and can be left again.
  await cannot.click();
  const decline = page.getByRole("dialog", { name: "Schaffen wir nicht" });
  await expect(decline.getByRole("radio")).toHaveCount(4);
  await expect(decline.getByText("Das hat keine Folgen für spätere Pakete.")).toBeVisible();
  await decline.getByText("Anderes").click();
  await expect(decline.getByRole("radio", { name: "Anderes" })).toBeChecked();
  await decline.getByRole("button", { name: "Absagen" }).click();
  await expect(decline.getByText("Bitte kurz schreiben, woran es liegt.")).toBeVisible();
  await expectAccessible(page, "offer, declining");
  await page.keyboard.press("Escape");
  await expect(decline).toBeHidden();

  // Taking is one button and one confirmation.
  await take.click();
  const confirm = page.getByRole("alertdialog", { name: "Paket annehmen?" });
  await expect(confirm.getByText("Ihr nehmt 36 Zählerwechsel Strom an, fällig bis 31.01.2027.")).toBeVisible();
  await expectAccessible(page, "offer, confirming");
  await confirm.getByRole("button", { name: "Annehmen" }).click();
  const outcome = page.locator("#offer-outcome");
  await expect(outcome).toHaveText("Angenommen am Do, 19.11.2026");
  await expect(outcome).toBeFocused();
  await expect(page.getByRole("region", { name: "Am Markt" }).getByRole("listitem")).toHaveCount(3);
  await expect(page.getByText("E. Engelke")).toBeVisible();
  await expect(take).toBeHidden();
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "offer, taken");

  // Back at the Desk the Paket is taken and its jobs are placed.
  await page.setViewportSize(DESK);
  await page.goto("/dev");
  await expect(page.getByText("Die Firma hat angenommen.")).toBeVisible();
  await page.getByRole("button", { name: "Zurück zur Koordination" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Elektro Meier GmbH\s· 36\sZählerwechsel/ })).toBeVisible();
  await expect(page.getByText("Angenommen am 19.11.2026")).toBeVisible();
  await expectAccessible(page, "Paket, taken");
  await page.goto("/desk/auftraege?state=placed");
  await expect(page.getByRole("status").filter({ hasText: "36 Aufträge" })).toBeVisible();
  watched.assertClean();
});

test("the Desk by keyboard: import, a second import that creates nothing, a deadline that lapses", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await startOver(page);

  await page.goto("/desk");
  await expect(page.getByRole("heading", { name: "Nichts zu tun." })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Bereiche" }).getByRole("link", { name: "Eingang" })).toHaveText("Eingang");
  await expectAccessible(page, "inbox, empty");

  // `g` then `i` jumps to Import; the heading has the focus.
  await page.keyboard.press("g");
  await page.keyboard.press("i");
  await expect(page.getByRole("heading", { level: 1, name: "Import" })).toBeFocused();
  await expect(page.getByText("Nichts wird gespeichert, bevor du importierst.")).toBeVisible();
  await expect(page.getByRole("button", { name: /Liste hierher ziehen oder Datei wählen/ })).toBeVisible();
  await expectAccessible(page, "import, file");

  await tabTo(page, page.getByRole("button", { name: "Beispielliste verwenden" }));
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Spalten zuordnen" })).toBeFocused();
  await expect(page.getByText("Alle Spalten erkannt.")).toBeVisible();
  await expectAccessible(page, "import, columns");

  // A column taken away is said above the table; choosing it again by keyboard cures it.
  const due = page.getByRole("button", { name: /Feld für die Spalte ‚Fällig bis‘/ });
  await tabTo(page, due);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Home");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("listitem").filter({ hasText: "Für ‚Fällig bis‘ fehlt noch eine Spalte." })).toBeVisible();
  await expect(due).toBeFocused();
  await expectAccessible(page, "import, a required field without a column");
  await page.keyboard.press("Enter");
  await page.keyboard.press("End");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(page.getByText("fehlt noch eine Spalte")).toBeHidden();

  await tabTo(page, page.getByRole("button", { name: "Prüfen" }));
  await page.keyboard.press("Enter");
  const result = page.getByRole("heading", { name: "37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich." });
  await expect(result).toBeFocused();
  await expect(page.getByText("Zeile 12 · PLZ · 4814")).toBeVisible();
  await expect(page.getByText("Die Postleitzahl hat fünf Ziffern.")).toBeVisible();
  await expect(page.getByText("1 Auftrag liegt in 48231; dafür gibt es keinen Rahmenvertrag. Er landet im Eingang.")).toBeVisible();
  await expect(page.getByText("0 sind schon vorhanden")).toBeVisible();
  await expectAccessible(page, "import, check");

  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: "Fehlerliste herunterladen" }).click();
  expect((await download).suggestedFilename()).toBe("fehler.csv");

  await result.focus();
  await tabTo(page, page.getByRole("button", { name: "37 Aufträge importieren" }));
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "37 Aufträge importiert." })).toBeFocused();
  await expect(page.getByRole("navigation", { name: "Bereiche" }).getByRole("link", { name: /Eingang/ })).toContainText("1 offener Punkt");
  await expectAccessible(page, "import, done");

  // The same list again creates nothing.
  await page.goto("/desk/import");
  await page.getByRole("button", { name: "Beispielliste verwenden" }).click();
  await expect(page.getByText("Wie beim letzten Mal zugeordnet.")).toBeVisible();
  await page.getByRole("button", { name: "Prüfen" }).click();
  await expect(page.getByRole("heading", { name: "0 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich." })).toBeVisible();
  await expect(page.getByText("37 sind schon vorhanden")).toBeVisible();
  await expect(page.getByText("In dieser Liste ist nichts Neues zu importieren.")).toBeVisible();
  await expect(page.getByRole("button", { name: /importieren$/ })).toHaveCount(0);

  // Aufträge: `/` goes to the search, arrow keys move between rows, Enter opens one.
  await page.keyboard.press("g");
  await page.keyboard.press("a");
  await expect(page.getByRole("heading", { level: 1, name: "Aufträge" })).toBeFocused();
  await expect(page.getByRole("status").filter({ hasText: "37 Aufträge" })).toBeVisible();
  await expectAccessible(page, "jobs");
  await page.keyboard.press("/");
  await expect(page.getByRole("searchbox", { name: "Aufträge durchsuchen" })).toBeFocused();
  await page.keyboard.type("haupt");
  await expect(page).toHaveURL(/q=haupt/);
  await expect(page.getByRole("status").filter({ hasText: "5 Aufträge" })).toBeVisible();
  await tabTo(page, page.getByRole("row").nth(1));
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: /^Auftrag PM-/ })).toBeFocused();
  await expect(page.getByRole("heading", { name: "Darf er?" })).toBeVisible();
  await expect(page.getByText("Auftrag angelegt")).toBeVisible();
  await expectAccessible(page, "job");

  // Eingang shows the job no framework covers.
  await page.keyboard.press("g");
  await page.keyboard.press("e");
  await expect(page.getByRole("heading", { name: "1 Auftrag ohne Rahmenvertrag" })).toBeVisible();
  await expect(page.getByText("Kein Rahmenvertrag deckt 48231 ab.")).toBeVisible();
  await expectAccessible(page, "inbox, uncovered");
  await page.getByRole("link", { name: "Aufträge zeigen" }).click();
  await expect(page).toHaveURL(/covered=false/);
  await expect(page.getByRole("status").filter({ hasText: "1 Auftrag" })).toBeVisible();

  // Pakete: the proposed Paket, „Darf die Firma?", the call-off by keyboard.
  await page.keyboard.press("g");
  await page.keyboard.press("p");
  await expect(page.getByRole("heading", { level: 1, name: "Pakete" })).toBeFocused();
  await expectAccessible(page, "Pakete");
  await tabTo(page, page.getByRole("link", { name: /Elektro Meier GmbH/ }));
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: /Elektro Meier GmbH\s· 36\sZählerwechsel/ })).toBeFocused();
  await expect(page.getByText("48143–48151 · fällig bis 31.01.2027")).toBeVisible();
  await expect(page.getByRole("region", { name: "Darf die Firma?" })).toContainText("Ja");
  await expectAccessible(page, "Paket, proposed");
  await tabTo(page, page.getByRole("button", { name: "Abrufen" }));
  await page.keyboard.press("Enter");
  await expect(page.locator("#package-state")).toContainText("Abgerufen am 19.11.2026 · Antwort bis 26.11.2026");
  await expect(page.locator("#package-state")).toBeFocused();
  await expect(page.getByRole("button", { name: "Abrufen" })).toHaveCount(0);
  await expectAccessible(page, "Paket, offered");

  // The keys are listed, and the dialog gives the focus back.
  const keys = page.getByRole("button", { name: "Tastenkürzel" });
  await keys.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog", { name: "Tastenkürzel" })).toBeVisible();
  await expectAccessible(page, "keys");
  await page.keyboard.press("Escape");
  await expect(keys).toBeFocused();

  // Nine days on nobody has answered: the Paket is back in Eingang.
  const link = await offerPath(page);
  for (let press = 0; press < 3; press += 1) {
    await page.getByRole("button", { name: "+3 Tage" }).click();
    await settle(page);
  }
  await page.goto("/desk");
  await expect(page.getByRole("heading", { name: "36 Zählerwechsel Strom · Elektro Meier GmbH" })).toBeVisible();
  await expect(page.getByText("Keine Antwort bis 26.11.2026.")).toBeVisible();
  await expectAccessible(page, "inbox, no answer");

  await page.goto(link);
  await expect(page.locator("#offer-outcome")).toHaveText("Die Antwortfrist ist am 26.11.2026 abgelaufen.");
  await expect(page.getByRole("main").getByRole("button")).toHaveCount(0);
  await expectAccessible(page, "offer, expired");

  await page.goto("/desk");
  await page.getByRole("button", { name: "Erneut abrufen" }).click();
  await expect(page.locator("#inbox-result")).toBeFocused();
  await expect(page.locator("#inbox-result")).toContainText("Abgerufen. Antwort bis");
  watched.assertClean();
});

test("the offer by keyboard, a firm that cannot, and a link that leads nowhere", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await startOver(page);
  await importAndCallOff(page);
  const link = await offerPath(page);

  // The link of the HTML part opens the offer in this window.
  await page.frameLocator("iframe").getByRole("link", { name: "Paket ansehen und antworten" }).click();
  await expect(page).toHaveURL(new RegExp(`${link}$`));
  await page.setViewportSize(PHONE);
  const take = page.getByRole("button", { name: "Paket annehmen" });
  await tabTo(page, take);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(take).toBeFocused();

  const cannot = page.getByRole("button", { name: "Schaffen wir nicht" });
  await tabTo(page, cannot);
  await page.keyboard.press("Enter");
  const decline = page.getByRole("dialog", { name: "Schaffen wir nicht" });
  await expect(decline).toBeVisible();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Space");
  await expect(decline.getByRole("radio", { name: "Keine Kapazität" })).toBeChecked();
  await tabTo(page, decline.getByRole("button", { name: "Absagen" }));
  await page.keyboard.press("Enter");
  const outcome = page.locator("#offer-outcome");
  await expect(outcome).toHaveText("Abgesagt am Do, 19.11.2026");
  await expect(outcome).toBeFocused();
  await expect(page.getByText("Grund: Keine Kapazität")).toBeVisible();
  await expect(page.getByRole("main").getByRole("button")).toHaveCount(0);
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "offer, declined");

  await page.goto("/a/never-issued");
  await expect(page.getByRole("heading", { level: 1, name: "Diesen Link gibt es nicht (mehr)." })).toBeVisible();
  await expect(page.getByRole("main").locator("*")).toHaveCount(1);
  await expectAccessible(page, "offer, unknown");

  // The Desk on the phone: the reason is in Eingang, in words.
  await page.goto("/desk");
  await expect(page.getByText("Die Firma schafft es nicht: Keine Kapazität.")).toBeVisible();
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "inbox on a phone");
  await page.getByRole("navigation", { name: "Bereiche" }).getByRole("link", { name: "Aufträge" }).click();
  await expect(page.getByRole("grid", { name: "Aufträge" })).toBeVisible();
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "jobs on a phone");
  await page.getByRole("navigation", { name: "Bereiche" }).getByRole("link", { name: "Pakete" }).click();
  await page.getByRole("link", { name: /Elektro Meier GmbH/ }).click();
  await expect(page.getByText(/^Offen seit 19\.11\.2026: Keine Kapazität/)).toBeVisible();
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "Paket, unplaced, on a phone");
  watched.assertClean();
});
