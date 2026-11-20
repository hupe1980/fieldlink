// Helpers for acceptance, statements and the Akte against a service in development mode.
import { expect, type Page } from "@playwright/test";

type PlayReport = { job_id: string | null; reference: string | null; statement_id: string | null; reached: string; steps: { step: string; sentences: string[] }[] };

/** The road by the play route, up to a state. */
export async function play(page: Page, until: "taken" | "submitted" | "accepted" | "sealed"): Promise<PlayReport> {
  const answer = await page.request.post("/api/v1/dev/play", { data: { until } });
  expect(answer.ok(), await answer.text()).toBe(true);
  return (await answer.json()) as PlayReport;
}

/** A development token of a role, for requests the test makes beside the page. */
export async function token(page: Page, role: "coordinator" | "firm" | "system"): Promise<string> {
  const answer = await page.request.get(`/api/v1/dev/session?role=${role}`);
  return ((await answer.json()) as { token: string }).token;
}

/** Open the firm's workspace in this page with a fresh firm link. */
export async function asFirm(page: Page, path: string) {
  const key = await token(page, "firm");
  await page.goto(`${path}#${key}`);
}

/** The Berlin day the service's clock shows. */
export async function serviceDay(page: Page): Promise<string> {
  const clock = (await (await page.request.get("/api/v1/dev/clock")).json()) as { now: string };
  return new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date(clock.now));
}
