// The visit against a service in development mode: a Monteur exchanges a meter on a
// 360 px phone with the sample photos and a camera that needs nobody, the result
// leaves as a signed event, a visit that cannot be done ends honestly, the firm's
// office is refused a person without a valid record, and a subscription that keeps
// failing is paused. Every new screen is read by axe in both colour schemes.
import { expect, test, type Page } from "@playwright/test";
import { assignHauptstrasse, DESK, devKey, expectAccessible, expectNoSidewaysScroll, PHONE, samplePhoto, settle, step, tabTo, takePackage, watch, watchLocation } from "./support";

// Each test walks a whole road and reads every screen with axe in both schemes.
test.setTimeout(180_000);

/** Open the job of a meter through the scanner, by a sample scan of its label. */
async function scanInto(page: Page, customer: RegExp) {
  await page.getByRole("button", { name: "Zähler scannen" }).click();
  const scanner = page.getByRole("dialog", { name: "Zähler scannen" });
  const choice = scanner.getByLabel("Beispiel-Scan für");
  const wanted = await choice.locator("option").filter({ hasText: customer }).first().getAttribute("value");
  await choice.selectOption(wanted ?? { index: 1 });
  return scanner;
}

test("a meter is exchanged on a 360 px phone, the result leaves, and the kept photo is acknowledged", async ({ page }) => {
  const watched = watch(page);
  const neverAsked = await watchLocation(page);
  await page.setViewportSize(DESK);
  await takePackage(page);

  // The start page keeps its order: the e-mail is read and the coordinator is back before step 7.
  await page.goto("/dev");
  await page.getByRole("button", { name: "E-Mail lesen" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Postausgang" })).toBeVisible();
  await page.goto("/dev");
  await page.getByRole("button", { name: "Zurück zur Koordination" }).click();
  await expect(page.getByText(/^Angenommen am/)).toBeVisible();

  // Steps 7 and 8: the test receiver, then the firm's office.
  await page.goto("/dev");
  await step(page, "Abo für den Testempfänger anlegen", /^Testereignis zugestellt \(204\)\.$/);
  await expect(page.getByText(/^whsec_/)).toBeVisible();
  await step(page, "Als Firma: Jonas einladen und die Hauptstraße zuteilen", /^\d+ Aufträge für Jonas Keller, heute\.$/);
  await expect(page.getByText("Nimm für den neuen Zähler zuerst das verwackelte Beispielfoto.")).toBeVisible();
  await expectAccessible(page, "start page, steps 7 and 8");

  // The phone frame on a wide screen holds the real page.
  await page.getByRole("button", { name: "Als Monteur: Zähler tauschen" }).click();
  await expect(page.frameLocator("iframe.phone").getByRole("heading", { level: 1, name: "Dein Tag" })).toBeVisible();
  await expectAccessible(page, "phone frame");

  // The phone itself.
  const key = await devKey(page, "monteur");
  await page.setViewportSize(PHONE);
  await page.goto(`/einsatz#${key}`);
  await expect(page.getByRole("heading", { level: 1, name: "Dein Tag" })).toBeVisible();
  expect(page.url()).not.toContain("flm_");
  await expect(page.getByText("Hallo Jonas")).toBeVisible();
  const building = page.getByRole("list", { name: /^Aufträge in Hauptstraße 12 · 48143 Musterstadt$/ });
  await expect(building.getByRole("listitem")).toHaveCount(4);
  await expectNoSidewaysScroll(page);
  // The built sheets keep their layers: the reset does not undo the screen's own padding.
  expect(await page.locator(".e-main").evaluate((main) => getComputedStyle(main).paddingInlineStart)).not.toBe("0px");
  await expectAccessible(page, "Einsatz, day");
  const scan = page.getByRole("button", { name: "Zähler scannen" });
  await expect(scan).toBeInViewport({ ratio: 1 });
  expect((await scan.boundingBox())!.height).toBeGreaterThanOrEqual(56);

  // A scanned label opens its job.
  const scanner = await scanInto(page, /Brinkmann|Wagner/);
  await expect(scanner.getByRole("textbox", { name: "Zählernummer eintippen" })).toBeVisible();
  await expectAccessible(page, "Einsatz, scanner");
  await scanner.getByRole("button", { name: "als Etikett" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Zählerwechsel Strom" })).toBeVisible();
  await expect(page.getByText(/^Zählwerke 1\.8\.1 kWh · 1\.8\.2 kWh$/)).toBeVisible();
  await expect(page.getByText("Erst beginnen, wenn du vor dem Zähler stehst.")).toBeVisible();
  await expectAccessible(page, "Einsatz, job");
  await page.getByRole("button", { name: "Besuch beginnen" }).click();
  await expect(page.getByText("Es fehlt noch:")).toBeVisible();
  await expect(page.getByRole("button", { name: "Fertig" })).toHaveCount(0);
  await expectAccessible(page, "Einsatz, job started");

  // Old meter: scan, readings with a decimal comma, the camera's own picture.
  await page.getByRole("link", { name: "Weiter" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Zählernummer scannen" })).toBeFocused();
  await expect(page.getByText("Alten Zähler ablesen · 1 von 7")).toBeVisible();
  await expectAccessible(page, "Einsatz, scan");
  await page.getByRole("button", { name: "als Etikett" }).click();
  await expect(page.getByText("Passt zum Auftrag.")).toBeVisible();
  await expect(page.locator(".e-read")).toHaveText(/^Gelesen: 1ESY\d+$/);
  await expectAccessible(page, "Einsatz, scan read");
  await page.getByRole("button", { name: "Weiter" }).click();

  await page.getByLabel("1.8.1 in kWh").fill("45210,5");
  await page.getByLabel("1.8.2 in kWh").fill("12a");
  await page.getByRole("button", { name: "Weiter" }).click();
  await expect(page.getByText("Bitte nur Ziffern und höchstens ein Komma.")).toBeVisible();
  await expectAccessible(page, "Einsatz, reading with a fault");
  await page.getByLabel("1.8.2 in kWh").fill("1200");
  await page.getByRole("button", { name: "Weiter" }).click();

  await expect(page.getByRole("heading", { level: 1, name: "Foto des alten Zählers" })).toBeVisible();
  // The bar is live before the shutter: the camera's frames are measured by the domain module.
  const meter = page.getByRole("meter", { name: "Schärfe" });
  await expect(meter).toHaveAttribute("aria-valuetext", /^[\d.]+ von mindestens 100$/, { timeout: 20_000 });
  await expect(page.locator(".e-hint")).toHaveText(/^(Scharf\.|Noch unscharf\. Ruhig halten oder näher heran\.|Zu dunkel\. Mehr Licht\.)$/);
  await expectAccessible(page, "Einsatz, camera");
  await page.getByRole("button", { name: "Foto aufnehmen" }).click();
  await expect(page.locator(".e-verdict")).toHaveText(/^(Scharf \([\d.]+\)\.|Unscharf \([\d.]+ von mindestens 100\)\.)$/);
  // Whatever the camera showed, the sample of the old meter is sharp.
  await page.getByRole("button", { name: "Noch einmal" }).click();
  await samplePhoto(page, "Alter Zähler", /^Scharf \([\d.]+\)\.$/);
  await expectAccessible(page, "Einsatz, photo sharp");
  await page.getByRole("button", { name: "Weiter" }).click();

  // New meter: typed serial, readings, and a photo that will not get sharp.
  await page.getByLabel("Zählernummer").fill("1ESY1160777001");
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByLabel("1.8.1 in kWh").fill("0");
  await page.getByLabel("1.8.2 in kWh").fill("0");
  await page.getByRole("button", { name: "Weiter" }).click();
  const blurred = /^Unscharf \([\d.]+ von mindestens 100\)\.$/;
  await samplePhoto(page, "Neuer Zähler, verwackelt", blurred);
  await expect(page.getByRole("button", { name: "Weiter" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Trotzdem behalten" })).toHaveCount(0);
  await expectAccessible(page, "Einsatz, photo blurred");
  for (let retake = 0; retake < 2; retake += 1) {
    await page.getByRole("button", { name: "Noch einmal" }).click();
    await samplePhoto(page, "Neuer Zähler, verwackelt", blurred);
  }
  await page.getByRole("button", { name: "Trotzdem behalten" }).click();
  const keep = page.getByRole("dialog", { name: "Warum geht es nicht schärfer?" });
  await expect(keep.getByRole("radio")).toHaveCount(4);
  await expect(keep.getByText("Das Foto wird im Büro des Auftraggebers angesehen.")).toBeVisible();
  await expectAccessible(page, "Einsatz, keeping a photo");
  await keep.getByText("Zu dunkel im Raum").click();
  await keep.getByRole("button", { name: "Behalten", exact: true }).click();
  await expect(page.getByText(/^Behalten: Zu dunkel im Raum\./)).toBeVisible();
  await page.getByRole("button", { name: "Weiter" }).click();

  await expect(page.getByRole("heading", { level: 1, name: "Eichmarken und Plomben" })).toBeVisible();
  await expectAccessible(page, "Einsatz, choice");
  await page.getByText("unversehrt").click();
  await page.getByRole("button", { name: "Weiter" }).click();

  // Everything is there: „Fertig" appears, and the service decides again.
  const finish = page.getByRole("button", { name: "Fertig" });
  await expect(finish).toBeVisible();
  await expect(page.getByText("Es fehlt noch:")).toHaveCount(0);
  await expectAccessible(page, "Einsatz, job complete");
  await finish.click();
  await expect(page.getByRole("heading", { level: 1, name: "Erledigt." })).toBeFocused();
  await expect(page.getByText("Das geht jetzt an Stadtwerke Musterstadt:")).toBeVisible();
  await expect(page.getByText("1.8.1: 45.210,5 kWh")).toBeVisible();
  await expect(page.getByText("Ein Foto wird im Büro des Auftraggebers angesehen.")).toBeVisible();
  await expect(page.getByRole("link", { name: "Nächster Auftrag" })).toBeVisible();
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "Einsatz, finished");
  await neverAsked();

  // The start page sees the submission; the receiver holds a signed event without a serial or reading.
  await page.setViewportSize(DESK);
  await page.goto("/dev");
  await expect(page.getByText(/^PM-\d+ ist eingereicht\.$/)).toBeVisible();
  await step(page, "Ergebnis ist draußen", /^de\.fieldlink\.job\.submitted für PM-\d+ ist beim Testempfänger angekommen\.$/);
  await expect(page.getByText("Signatur gültig")).toBeVisible();
  await expect(page.locator("pre.result")).toContainText('"shape": "device-change.v1"');
  await expect(page.locator("pre.result")).toContainText('"serial": "1ESY1160777001"');
  await expect(page.getByText(/fieldlink job result PM-\d+ --server/)).toBeVisible();
  await expectAccessible(page, "start page, all steps");
  await page.getByRole("link", { name: "Testempfänger" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Testempfänger" })).toBeVisible();
  const message = page.getByRole("listitem").filter({ hasText: "de.fieldlink.job.submitted" }).first();
  await expect(message.getByText("Signatur gültig")).toBeVisible();
  await expect(message.locator("pre")).toContainText("/result");
  await expect(message.locator("pre")).not.toContainText(/1ESY|45210|Brinkmann|Hauptstraße/);
  await expectAccessible(page, "test receiver");

  // Eingang has the kept photo; „Gesehen" on the job's page takes the row away.
  await page.goto("/desk");
  const row = page.getByRole("listitem").filter({ hasText: "Foto mit Begründung behalten: Zu dunkel im Raum." });
  await expect(row).toBeVisible();
  await expectAccessible(page, "inbox with a kept photo");
  await row.getByRole("link", { name: "Ansehen" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /^Auftrag PM-\d+$/ })).toBeVisible();
  await expect(page.getByText("ausgeführt von Jonas Keller")).toBeVisible();
  await expect(page.getByText(/device-change\.v1/).first()).toBeVisible();
  await expectAccessible(page, "job with a visit");
  await page.getByRole("button", { name: "Gesehen" }).click();
  await expect(page.getByRole("button", { name: "Gesehen" })).toHaveCount(0);
  await page.goto("/desk");
  await expect(page.getByText("Foto mit Begründung behalten: Zu dunkel im Raum.")).toHaveCount(0);
  watched.assertClean();
});

test("„Kein Zugang“ twice fails the job, and Eingang says so", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await takePackage(page);
  const key = await assignHauptstrasse(page);
  await page.setViewportSize(PHONE);
  await page.goto(`/einsatz#${key}`);
  const job = page.getByRole("list", { name: /^Aufträge in Hauptstraße 12 · / }).getByRole("link").first();
  await job.click();

  for (const attempt of [1, 2]) {
    await page.getByRole("button", { name: "Besuch beginnen" }).click();
    await page.getByRole("link", { name: "Geht nicht" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Was ist los?" })).toBeFocused();
    const end = page.getByRole("button", { name: "Besuch so beenden" });
    await expect(end).toBeDisabled();
    if (attempt === 1) await expectAccessible(page, "Einsatz, outcome");
    await page.getByText("Kein Zugang").click();
    await page.getByText("Zählerraum verschlossen").click();
    await expect(page.getByText("Pflicht")).toBeVisible();
    await expect(end).toBeDisabled();
    await expect(page.getByText(attempt === 1 ? "Verantwortlich: Kunde. Der Auftrag bleibt bei euch; das war Besuch 1 von 2." : "Verantwortlich: Kunde. Damit ist der Auftrag gescheitert und geht an den Auftraggeber zurück.")).toBeVisible();
    if (attempt === 1) await expectAccessible(page, "Einsatz, outcome chosen");
    await page.getByRole("link", { name: "Foto aufnehmen" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Foto" })).toBeVisible();
    if (attempt === 1) await expectAccessible(page, "Einsatz, outcome photo");
    await page.getByRole("button", { name: "Beispielfoto verwenden" }).click();
    await page.getByRole("dialog", { name: "Beispielfoto" }).getByRole("button", { name: "Verschlossene Tür" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Was ist los?" })).toBeVisible();
    await expect(end).toBeEnabled();
    await end.click();
    await expect(page.getByRole("heading", { level: 1, name: "Besuch beendet." })).toBeVisible();
    await expect(page.getByText("Verantwortlich: Kunde")).toBeVisible();
    if (attempt === 1) {
      await expectAccessible(page, "Einsatz, visit ended");
      await page.goBack();
      await expect(page.getByText("1 von 2 Besuchen gescheitert")).toBeVisible();
    }
  }
  await page.getByRole("link", { name: "Zurück zum Tag" }).first().click();
  await expect(page.getByRole("list", { name: /^Aufträge in Hauptstraße 12 · / }).getByRole("link").first()).toContainText("Kein Zugang");
  await expectAccessible(page, "Einsatz, day after a failed job");

  await page.setViewportSize(DESK);
  await page.goto("/desk");
  const row = page.getByRole("listitem").filter({ hasText: /Gescheitert nach 2 Besuchen: Kein Zugang\. Verantwortlich: Kunde\./ });
  await expect(row).toBeVisible();
  await row.getByRole("link", { name: "Ansehen" }).click();
  await expect(page.getByText("Der Auftrag ist gescheitert: Kein Zugang.")).toBeVisible();
  await expectAccessible(page, "job, failed");
  await page.goto("/desk/auftraege?state=failed");
  await expect(page.getByRole("status").filter({ hasText: "1 Auftrag" })).toBeVisible();
  watched.assertClean();
});

test("the firm's workspace by keyboard: a link shown once, and a person without a valid record is refused", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await takePackage(page);
  await page.goto("/dev");
  const key = await devKey(page, "firm");
  await page.goto(`/f#${key}`);
  await expect(page.getByRole("heading", { level: 1, name: "Eure Aufträge" })).toBeVisible();
  expect(page.url()).not.toContain("flf_");
  await expect(page.getByText(/^36 offen · 0 zugeteilt · 0 erledigt · 0 gescheitert$/)).toBeVisible();
  await expectAccessible(page, "workspace, streets");

  // Monteure: a link for Lea Brandt, by keyboard, shown once.
  await tabTo(page, page.getByRole("link", { name: "Monteure" }));
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Eure Monteure" })).toBeFocused();
  await expect(page.getByText(/31\.10\.2026/).first()).toBeVisible();
  await expectAccessible(page, "workspace, Monteure");
  await tabTo(page, page.getByRole("button", { name: "Link erzeugen für Lea Brandt" }));
  await page.keyboard.press("Enter");
  const link = page.getByRole("dialog", { name: "Link für Lea Brandt" });
  await expect(link.getByRole("textbox", { name: "Adresse" })).toHaveValue(/\/einsatz#flm_/);
  await expectAccessible(page, "workspace, link dialog");
  await tabTo(page, link.getByRole("button", { name: "Fertig" }));
  await page.keyboard.press("Enter");
  await expect(link).toBeHidden();
  await expect(page.getByRole("main")).not.toContainText("flm_");

  // Hauptstraße to her: refused with the reason, nothing assigned.
  await tabTo(page, page.getByRole("link", { name: "Aufträge", exact: true }));
  await page.keyboard.press("Enter");
  await tabTo(page, page.getByRole("row", { name: /Hauptstraße/ }).getByRole("link", { name: "Straße zuteilen" }));
  await page.keyboard.press("Enter");
  const sheet = page.getByRole("dialog", { name: /^\d+ Aufträge zuteilen$/ });
  await expect(sheet.getByText("Nur ihr seht, wer was macht.")).toBeVisible();
  await expectAccessible(page, "workspace, assigning");
  await tabTo(page, sheet.getByRole("button", { name: /Wer\?$/ }));
  await page.keyboard.press("Enter");
  await page.getByRole("option", { name: /^Lea Brandt/ }).press("Enter");
  await tabTo(page, sheet.getByRole("button", { name: "Zuteilen", exact: true }));
  await page.keyboard.press("Enter");
  await expect(sheet.getByText(/^Lea Brandt darf Zählerwechsel .* nicht ausführen:/)).toBeVisible();
  await expect(sheet.getByText(/31\.10\.2026/)).toBeVisible();
  await page.keyboard.press("Escape");
  await page.goto("/f");
  await expect(page.getByText(/^36 offen · 0 zugeteilt · /)).toBeVisible();

  // At 360 px the tables are lists and nothing scrolls sideways.
  await page.setViewportSize(PHONE);
  await page.goto("/f/strasse/48143/Hauptstra%C3%9Fe");
  await expect(page.getByRole("heading", { level: 1, name: "Hauptstraße, 48143" })).toBeVisible();
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "workspace, street on a phone");
  watched.assertClean();
});

test("Abos by keyboard: a refused address, a secret shown once, and a subscription paused after failing", async ({ page }) => {
  const watched = watch(page);
  await page.setViewportSize(DESK);
  await takePackage(page);
  await page.goto("/desk");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.keyboard.press("g");
  await page.keyboard.press("b");
  await expect(page.getByRole("heading", { level: 1, name: "Abos" })).toBeFocused();
  await expect(page.getByText("Noch kein Abo.")).toBeVisible();
  await expectAccessible(page, "Abos, empty");

  await tabTo(page, page.getByRole("button", { name: "Abo anlegen" }).first());
  await page.keyboard.press("Enter");
  const sheet = page.getByRole("dialog", { name: "Abo anlegen" });
  await sheet.getByRole("textbox", { name: "Name" }).fill("Abrechnung");
  await sheet.getByRole("textbox", { name: "Adresse (https)" }).fill("https://127.0.0.1/x");
  for (const name of ["Aufträge (de.fieldlink.job.*)", "Besuche (de.fieldlink.visit.*)"]) {
    await tabTo(page, sheet.getByRole("checkbox", { name }));
    await page.keyboard.press("Space");
    await expect(sheet.getByRole("checkbox", { name })).toBeChecked();
  }
  await tabTo(page, sheet.getByRole("button", { name: "Anlegen" }));
  await page.keyboard.press("Enter");
  await expect(sheet.getByText("Diese Adresse ist nicht öffentlich erreichbar. Interne Adressen trägt der Betrieb in der Konfiguration ein.")).toBeVisible();
  await expectAccessible(page, "Abos, refused address");
  await sheet.getByRole("textbox", { name: "Adresse (https)" }).fill(`${new URL(page.url()).origin}/api/v1/dev/sink?fail=1`);
  await tabTo(page, sheet.getByRole("button", { name: "Anlegen" }));
  await page.keyboard.press("Enter");
  const secret = page.getByRole("alertdialog", { name: "Geheimnis" });
  const value = await secret.getByRole("textbox", { name: "Geheimnis" }).inputValue();
  expect(value).toMatch(/^whsec_/);
  await expectAccessible(page, "Abos, secret");
  await expect(secret.getByRole("button", { name: "Fertig" })).toBeDisabled();
  await tabTo(page, secret.getByRole("checkbox", { name: "Ich habe es gesichert" }));
  await page.keyboard.press("Space");
  await tabTo(page, secret.getByRole("button", { name: "Fertig" }));
  await page.keyboard.press("Enter");
  await expect(secret).toBeHidden();
  expect(await page.content()).not.toContain(value);

  // A visit ends: its event cannot be delivered, and after the last try the subscription is paused.
  const key = await assignHauptstrasse(page);
  await page.setViewportSize(PHONE);
  await page.goto(`/einsatz#${key}`);
  await page.getByRole("list", { name: /^Aufträge in Hauptstraße 12 · / }).getByRole("link").first().click();
  await page.getByRole("button", { name: "Besuch beginnen" }).click();
  await page.getByRole("link", { name: "Geht nicht" }).click();
  await page.getByText("Niemand angetroffen").click();
  await page.getByRole("button", { name: "Besuch so beenden" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Besuch beendet." })).toBeVisible();

  await page.setViewportSize(DESK);
  await page.goto("/desk/abos");
  await page.getByRole("row", { name: /Abrechnung/ }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Abrechnung" })).toBeVisible();
  await expect(page.getByRole("row", { name: /visit\.failed.*wartet/ })).toBeVisible();
  await expectAccessible(page, "Abo with a waiting delivery");
  // Each wait of the schedule counts from the attempt before it, so every later attempt needs
  // the clock moved on once more: nine times after the first, a day covering the longest wait.
  const paused = page.getByText("angehalten").first();
  for (let attempt = 2; attempt <= 12 && !(await paused.isVisible()); attempt += 1) {
    await page.getByRole("button", { name: "+1 Tag" }).click();
    // The attempt follows the clock within moments; the page shows it when read again.
    await page.waitForTimeout(1500);
    await page.reload();
    await expect(page.getByRole("heading", { level: 1, name: "Abrechnung" })).toBeVisible();
    await settle(page);
  }
  await expect(paused).toBeVisible();
  await page.getByRole("row", { name: /visit\.failed.*fehlgeschlagen/ }).click();
  await expect(page.getByRole("table", { name: "Versuche" }).getByRole("row")).toHaveCount(11);
  await expectAccessible(page, "Abo, tries of a failed delivery");
  await page.keyboard.press("Escape");
  await page.goto("/desk");
  const row = page.getByRole("listitem").filter({ hasText: "Abo ‚Abrechnung‘ angehalten" });
  await expect(row.getByRole("link", { name: "Zustellprotokoll zeigen" })).toBeVisible();
  await expectAccessible(page, "inbox with a paused subscription");
  watched.assertClean();
});
