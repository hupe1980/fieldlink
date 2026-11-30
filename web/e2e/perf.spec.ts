// Web vitals of the money screens on a mid-range phone: Chromium slowed four
// times, „Slow 4G", no cache, the service in development mode on loopback with
// the road's data. Each page is loaded three times; the median counts and is
// printed beside its budget. A value above its budget fails.
import { expect, test, type Page } from "@playwright/test";
import { assignHauptstrasse, settle, startOver } from "./support";
import { play, token } from "./money";

const PROFILE = { width: 412, height: 823, deviceScaleFactor: 1.75 };
const BUDGET = { fcp: 1800, lcp: 2500, inp: 200, cls: 0.1 };
const RUNS = 3;

type Vitals = { fcp: number; lcp: number; inp: number; cls: number };

/** Observers that run before any script of the page: paint, the last LCP before input, the longest interaction, shifts without input. */
const OBSERVE = () => {
  const vitals = { fcp: 0, lcp: 0, inp: 0, cls: 0, input: false };
  (window as unknown as { __vitals: typeof vitals }).__vitals = vitals;
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) if (entry.name === "first-contentful-paint") vitals.fcp = entry.startTime;
  }).observe({ type: "paint", buffered: true });
  new PerformanceObserver((list) => {
    if (!vitals.input) for (const entry of list.getEntries()) vitals.lcp = entry.startTime;
  }).observe({ type: "largest-contentful-paint", buffered: true });
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      vitals.input = true;
      vitals.inp = Math.max(vitals.inp, entry.duration);
    }
  }).observe({ type: "event", buffered: true, durationThreshold: 16 } as PerformanceObserverInit);
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries() as (PerformanceEntry & { value: number; hadRecentInput: boolean })[]) if (!entry.hadRecentInput) vitals.cls += entry.value;
  }).observe({ type: "layout-shift", buffered: true });
};

async function throttle(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Network.enable");
  await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
  await cdp.send("Network.emulateNetworkConditions", { offline: false, latency: 150, downloadThroughput: (1.6 * 1024 * 1024) / 8, uploadThroughput: (750 * 1024) / 8 });
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  return cdp;
}

const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)] ?? 0;

/** Load `path` three times, run `interact` each time, and hold the medians to the budget. */
async function measure(page: Page, name: string, path: string, interact: (page: Page) => Promise<void>) {
  const runs: Vitals[] = [];
  for (let run = 0; run < RUNS; run += 1) {
    const cdp = await throttle(page);
    await page.goto(path);
    await settle(page);
    await interact(page);
    await page.waitForTimeout(500);
    runs.push(await page.evaluate(() => (window as unknown as { __vitals: Vitals }).__vitals));
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: 1 });
    await cdp.detach();
  }
  const result: Vitals = { fcp: median(runs.map((r) => r.fcp)), lcp: median(runs.map((r) => r.lcp)), inp: median(runs.map((r) => r.inp)), cls: median(runs.map((r) => r.cls)) };
  for (const key of ["fcp", "lcp", "inp", "cls"] as const) {
    const unit = key === "cls" ? "" : " ms";
    const value = key === "cls" ? result[key].toFixed(3) : Math.round(result[key]);
    console.log(`${result[key] <= BUDGET[key] ? "✓" : "✗"} ${name} ${key.toUpperCase()}: ${value}${unit}, budget ${BUDGET[key]}${unit}`);
  }
  expect.soft(result.fcp, `${name} FCP`).toBeLessThanOrEqual(BUDGET.fcp);
  expect.soft(result.lcp, `${name} LCP`).toBeLessThanOrEqual(BUDGET.lcp);
  expect.soft(result.inp, `${name} INP`).toBeLessThanOrEqual(BUDGET.inp);
  expect.soft(result.cls, `${name} CLS`).toBeLessThanOrEqual(BUDGET.cls);
}

test.use({ viewport: { width: PROFILE.width, height: PROFILE.height }, deviceScaleFactor: PROFILE.deviceScaleFactor, isMobile: true, hasTouch: true });

type SeedReport = { waiting: number; statement_id: string; photo_job_id: string };

test("the money screens and Einsatz's day are within their web vitals on a mid-range phone", async ({ page }) => {
  test.setTimeout(900_000);
  await page.addInitScript(OBSERVE);
  await startOver(page);

  await play(page, "taken");
  const monteur = await assignHauptstrasse(page);
  await measure(page, "Einsatz's day", `/einsatz#${monteur}`, async (p) => {
    await p.locator(".e-job").first().click();
  });

  // 60 waiting jobs, an open statement of 500 lines, a job with ten photos.
  const seeded = await page.request.post("/api/v1/dev/seed-performance", { data: {} });
  expect(seeded.ok(), await seeded.text()).toBe(true);
  const seed = (await seeded.json()) as SeedReport;
  expect(seed.waiting).toBeGreaterThanOrEqual(60);

  await measure(page, "Abnahme", "/desk/abnahme", async (p) => {
    await p.getByRole("checkbox", { name: /^PERF-W.* auswählen$/ }).first().check();
  });
  await measure(page, "the Akte", `/desk/auftraege/${seed.photo_job_id}/akte`, async (p) => {
    // The job with ten photos has no statement yet: the copied digest is its result's.
    await p.getByRole("button", { name: /^Kopieren: Prüfsumme/ }).first().click();
  });
  await measure(page, "a statement of 500 lines", `/desk/abrechnung/${seed.statement_id}`, async (p) => {
    await p.getByRole("link", { name: /^Warum\? PERF-S/ }).first().click();
  });

  const firm = await token(page, "firm");
  await page.evaluate((key) => localStorage.setItem("fieldlink.firm", key), firm);
  await measure(page, "the firm's statements", "/f/abrechnung", async (p) => {
    await p.getByRole("link", { name: /^KW \d+\/\d{4}$/ }).first().click();
  });
  await measure(page, "the firm's statement", `/f/abrechnung/${seed.statement_id}`, async (p) => {
    await p.getByRole("link", { name: /^Widersprechen: PERF-S/ }).first().click();
  });

  await page.goto(`/f/abrechnung/${seed.statement_id}`);
  const objections = page.getByRole("link", { name: /^Widersprechen: / });
  await expect(objections).toHaveCount(50);
  await page.getByRole("button", { name: "Weitere laden" }).click();
  await expect(objections).toHaveCount(100);
  await objections.nth(99).click();
  await expect(page.getByRole("dialog")).toBeVisible();
});
