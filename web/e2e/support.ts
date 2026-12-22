// Shared end-to-end helpers: fail on script errors and policy violations, run
// axe with the WCAG 2.2 AA tags in light, dark and more contrast, and walk the road by
// its screens. Nothing here knows whether the service is real or the mock.
import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page } from "@playwright/test";

/** The WCAG tags axe checks; `wcag22aa` turns on target-size. */
export const WCAG = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];

/** Collect what must never happen on a page. */
export function watch(page: Page) {
  const problems: string[] = [];
  page.on("pageerror", (error) => {
    // stack.css opts into cross-document view transitions; a navigation that interrupts one only skips the animation.
    if (/^Transition was aborted because of invalid state/.test(error.message)) return;
    problems.push(`script error: ${error.message}`);
  });
  page.on("console", (message) => {
    if (message.type() === "error" && /Content.Security.Policy|Refused to (load|execute|apply|connect|frame)/i.test(message.text())) {
      // An e-mail's inline styles are refused by design: the message is read with its styles removed.
      if (!/about:srcdoc/.test(message.location().url) && !/style/i.test(message.text())) problems.push(`policy: ${message.text()}`);
    }
  });
  return { assertClean: () => expect(problems).toEqual([]) };
}

/** Wait until no region is loading. */
export async function settle(page: Page) {
  await page.waitForFunction(() => !document.querySelector("[aria-busy='true']"), null, { timeout: 15_000 });
  await page.waitForTimeout(250);
}

/** Every axe violation on the page as it is now. */
export async function violations(page: Page): Promise<string[]> {
  // The outbox shows an e-mail in a sandboxed frame no script may enter; the message is the service's document.
  const results = await new AxeBuilder({ page }).withTags(WCAG).exclude(".mail-frame").analyze();
  return results.violations.map((v) => {
    const node = v.nodes[0];
    const covered = node?.any[0]?.relatedNodes?.map((related) => related.html.slice(0, 80)).join(", ");
    return `${v.id} (${v.impact}) — ${v.help} — ${v.nodes.length}× ${node?.html.slice(0, 120)}${node?.any[0]?.message ? ` — ${node.any[0].message}` : ""}${covered ? ` — near ${covered}` : ""}`;
  });
}

/** No violation in the light scheme, the dark one, and under more contrast. */
export async function expectAccessible(page: Page, screen: string) {
  await settle(page);
  for (const [colorScheme, contrast] of [
    ["light", "no-preference"],
    ["dark", "no-preference"],
    ["light", "more"],
  ] as const) {
    await page.emulateMedia({ colorScheme, contrast });
    // Colours ease into the other scheme; axe must read the settled ones.
    await page.waitForTimeout(250);
    expect(await violations(page), `${screen} (${colorScheme}${contrast === "more" ? ", more contrast" : ""})`).toEqual([]);
  }
  await page.emulateMedia({ colorScheme: "light", contrast: "no-preference" });
}

/** Nothing is wider than the screen. */
export async function expectNoSidewaysScroll(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
}

/** Press Tab until the wanted control has the focus; fails if the keyboard cannot reach it. */
export async function tabTo(page: Page, target: Locator, limit = 60) {
  for (let presses = 0; presses < limit; presses += 1) {
    if (await target.evaluate((node) => node === document.activeElement).catch(() => false)) return;
    await page.keyboard.press("Tab");
  }
  await expect(target, "reachable with Tab").toBeFocused();
}

/** The start page of development mode, emptied. */
export async function startOver(page: Page) {
  await page.goto("/dev");
  await page.getByRole("button", { name: "Von vorn" }).click();
  await expect(page.getByRole("button", { name: "Beispielliste prüfen" })).toBeEnabled();
  await settle(page);
}

/** One step of the start page by its button, until its result is written. */
export async function step(page: Page, name: string, result: RegExp) {
  await page.getByRole("button", { name, exact: true }).click();
  await expect(page.getByText(result)).toBeVisible();
}

/** The path of the offer link in the newest e-mail of the outbox. */
export async function offerPath(page: Page): Promise<string> {
  await page.goto("/dev/mail");
  const link = page.locator("pre.mail-text a").first();
  await expect(link).toBeVisible();
  return new URL((await link.getAttribute("href")) ?? "", page.url()).pathname;
}

/** Import the sample list through the Desk and call the proposed Paket off; ends on the Paket's page. */
export async function importAndCallOff(page: Page) {
  await page.goto("/desk/import");
  await page.getByRole("button", { name: "Beispielliste verwenden" }).click();
  await page.getByRole("button", { name: "Prüfen" }).click();
  await page.getByRole("button", { name: /Aufträge importieren$/ }).click();
  await page.getByRole("heading", { name: /importiert\.$/ }).waitFor();
  await page.getByRole("link", { name: "Elektro Meier GmbH" }).click();
  await page.getByRole("button", { name: "Abrufen" }).click();
  await expect(page.getByText(/^Abgerufen am/)).toBeVisible();
}

/** A phone in a cellar: 360 px wide. */
export const PHONE = { width: 360, height: 740 };
export const DESK = { width: 1280, height: 800 };

/** A development link key, asked for by the page as the development bar does. */
export async function devKey(page: Page, role: "firm" | "monteur", person = "jonas-keller"): Promise<string> {
  return page.evaluate(
    async ([wanted, who]) => {
      const response = await fetch(`/api/v1/dev/session?role=${wanted}&person=${who}`);
      return ((await response.json()) as { token: string }).token;
    },
    [role, person],
  );
}

/** The six steps of the start page up to a taken Paket, the offer answered on its own page. */
export async function takePackage(page: Page) {
  await startOver(page);
  await step(page, "Beispielliste prüfen", /Zeilen bereit/);
  await step(page, "Importieren", /Aufträge importiert/);
  await step(page, "Paket abrufen", /^Abgerufen, Antwort bis/);
  const offer = await offerPath(page);
  await page.goto(offer);
  await page.getByRole("button", { name: "Paket annehmen" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Annehmen" }).click();
  await expect(page.locator("#offer-outcome")).toContainText("Angenommen am");
}

/** Jonas Keller gets a link and every job of Hauptstraße for today, as the firm's office; ends with his key. */
export async function assignHauptstrasse(page: Page): Promise<string> {
  await page.goto("/dev");
  return page.evaluate(async () => {
    const session = async (role: string) => ((await (await fetch(`/api/v1/dev/session?role=${role}`)).json()) as { token: string }).token;
    const firm = { authorization: `Bearer ${await session("firm")}`, "content-type": "application/json" };
    await fetch("/api/v1/firm/people/jonas-keller/link", { method: "POST", headers: firm, body: "{}" });
    const now = ((await (await fetch("/api/v1/dev/clock")).json()) as { now: string }).now;
    const day = new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date(now));
    const assigned = await fetch("/api/v1/firm/assignments", { method: "POST", headers: firm, body: JSON.stringify({ person: "jonas-keller", day, jobs: null, street: { postcode: "48143", street: "Hauptstraße" } }) });
    if (!assigned.ok) throw new Error(`assignment refused: ${assigned.status}`);
    return session("monteur");
  });
}

/** Choose a sample photo on a photo screen and wait for the service's verdict. */
export async function samplePhoto(page: Page, label: string, verdict: RegExp) {
  await page.getByRole("button", { name: "Beispielfoto verwenden" }).click();
  await page.getByRole("dialog", { name: "Beispielfoto" }).getByRole("button", { name: label, exact: true }).click();
  await expect(page.locator(".e-verdict")).toHaveText(verdict);
}

/** Record how often a page asks where the device is; Einsatz never does. */
export async function watchLocation(page: Page) {
  await page.addInitScript(() => {
    const asked = { count: 0 };
    (window as unknown as { __asked: typeof asked }).__asked = asked;
    for (const method of ["getCurrentPosition", "watchPosition"] as const) {
      Object.defineProperty(Geolocation.prototype, method, { value: () => void (asked.count += 1) });
    }
  });
  return async () => expect(await page.evaluate(() => (window as unknown as { __asked: { count: number } }).__asked.count)).toBe(0);
}

/** The brand mark keeps its icon size on every entry: it has no size of its own. */
export async function expectSmallMark(page: Page) {
  const box = await page.locator(".brand-mark").first().boundingBox();
  expect(box?.width ?? 0).toBeLessThanOrEqual(40);
}
