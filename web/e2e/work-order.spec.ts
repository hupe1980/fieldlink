// Requested work on the Desk: a register asks for a visit, each device is a job, and
// the job's page leads to the other one.
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import type { Schemas } from "../src/api/lite";
import { DESK, expectAccessible, expectNoSidewaysScroll, PHONE, watch } from "./support";

test("a requested visit is a job per device, each a step from the other", async ({ page, request }) => {
  const watched = watch(page);
  const { token } = (await (await request.get("/api/v1/dev/session?role=coordinator")).json()) as Schemas["DevSession"];
  const headers = { authorization: `Bearer ${token}` };
  const sample = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../examples/field-work/work-request.json"), "utf8")) as Schemas["WorkRequest"];
  const reference = `register:${randomUUID().slice(0, 8)}`;
  const answer = await request.post("/api/v1/workOrder", { headers, data: { ...sample, client_reference: reference } });
  test.skip(answer.status() === 503, "The running service has no mapping for requested work.");
  expect(answer.status(), await answer.text()).toBe(201);
  const found = (await (await request.get("/api/v1/jobs", { headers, params: { reference: `${reference}#1` } })).json()) as { items: { id: string }[] };

  await page.setViewportSize(DESK);
  await page.goto(`/desk/auftraege/${found.items[0]?.id}`);
  const card = page.getByRole("region", { name: "Arbeitsauftrag" });
  await expect(card).toContainText(reference);
  await expect(card).toContainText("Eichfrist endet");
  await expectAccessible(page, "a requested job");
  await page.setViewportSize(PHONE);
  await expectNoSidewaysScroll(page);
  await card.getByRole("link", { name: "Wechsel" }).click();
  await expect(page.getByRole("heading", { level: 1, name: `Auftrag ${reference}#2` })).toBeVisible();
  watched.assertClean();
});
