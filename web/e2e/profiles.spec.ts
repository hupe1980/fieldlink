// Run against catalog/example-field-work and examples/field-work. FIELDLINK_PROFILE_E2E=1
// requires the catalogue even when the service is configured for the meter-only road.
import { createHash, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test, type APIResponse, type Page } from "@playwright/test";
import type { Schemas } from "../src/api/lite";
import { expectAccessible, expectNoSidewaysScroll, PHONE, watch } from "./support";

async function body<T>(response: APIResponse): Promise<T> {
  await expect(response).toBeOK();
  return response.json() as Promise<T>;
}

function example(file: string): Schemas["JobDocument"] {
  return JSON.parse(readFileSync(resolve(import.meta.dirname, "../..", "examples/field-work", file), "utf8")) as Schemas["JobDocument"];
}

async function openAssigned(page: Page, reference: string) {
  const search = page.getByRole("searchbox", { name: "Auftragsreferenz suchen" });
  await search.fill(reference);
  await page.getByRole("link", { name: new RegExp(reference) }).click();
  await expect(page.getByText(`Auftrag ${reference}`, { exact: true })).toBeVisible();
  await expect(page.locator("main")).not.toContainText(/Zähler|Zählwerke/);
  await page.getByRole("button", { name: "Besuch beginnen" }).click();
}

test("assigned repair, commissioning and inspection work reaches each immutable result on a phone", async ({ page, request, baseURL }) => {
  const auth = async (role: string) => {
    const session = await body<Schemas["DevSession"]>(await request.get(`/api/v1/dev/session?role=${role}`));
    return { authorization: `Bearer ${session.token}` };
  };
  const desk = await auth("coordinator");
  const token = randomUUID().slice(0, 8);
  const docs = ["telco-repair", "hems-commissioning", "site-inspection"].map((type, index) => ({ ...example(`${type}.json`), reference: `Field-${index}-${token}` }));
  const data = { documents: docs };
  const dry = await body<Schemas["ArrivalResult"]>(await request.post("/api/v1/jobs?dry_run=true", { headers: desk, data }));
  const meterOnly = dry.rows.length === docs.length && dry.rows.every((row) => row.faults.some((fault) => fault.code === "unknown-job-type"));
  test.skip(meterOnly && process.env.FIELDLINK_PROFILE_E2E !== "1", "The running service uses the meter-only catalogue.");
  expect(dry.summary.ready, JSON.stringify(dry.rows)).toBe(3);
  const imported = await body<Schemas["ArrivalResult"]>(await request.post("/api/v1/jobs", { headers: desk, data }));
  expect(imported.summary.created).toBe(3);
  expect(imported.packages).toHaveLength(3);
  for (const paket of imported.packages ?? []) {
    await expect(await request.post(`/api/v1/packages/${paket.id}/call-off`, { headers: desk })).toBeOK();
    const mail = await body<Schemas["MailList"]>(await request.get("/api/v1/dev/mail"));
    const message = await body<Schemas["Mail"]>(await request.get(`/api/v1/dev/mail/${mail.items[0]?.id}`));
    const key = new URL(message.links[0] ?? "").pathname.split("/").at(-1);
    await expect(await request.post(`/api/v1/offers/${key}/take`, { headers: { origin: new URL(baseURL ?? "").origin }, data: {} })).toBeOK();
  }

  const coordinatorJobs = await Promise.all(docs.map(async (doc) => {
    const found = await body<{ items: { id: string; reference: string }[] }>(await request.get("/api/v1/jobs", { params: { reference: doc.reference }, headers: desk }));
    const job = found.items.find((item) => item.reference === doc.reference);
    if (!job) throw new Error(`Missing imported job ${doc.reference}`);
    return job;
  }));
  const firm = await auth("firm");
  const technician = await body<Schemas["MonteurLink"]>(await request.post("/api/v1/firm/people/jonas-keller/link", { headers: firm, data: {} }));
  const clock = await body<{ now: string }>(await request.get("/api/v1/dev/clock"));
  const day = new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date(clock.now));
  const [repair, commissioning, inspection] = coordinatorJobs;
  if (!repair || !commissioning || !inspection) throw new Error("Three jobs expected");
  await expect(await request.post("/api/v1/firm/assignments", { headers: firm, data: { person: "jonas-keller", day, street: null, jobs: [repair.id, inspection.id] } })).toBeOK();

  await page.goto(`/f#${firm.authorization.slice("Bearer ".length)}`);
  await page.getByRole("button", { name: `Zuteilen · ${commissioning.reference}` }).click();
  const assignment = page.getByRole("dialog", { name: "1 Auftrag zuteilen" });
  await assignment.getByRole("button", { name: /Wer\?$/ }).click();
  await page.getByRole("option", { name: /^Jonas Keller/ }).click();
  await assignment.getByLabel("Wann?").fill(day);
  await assignment.getByRole("button", { name: "Zuteilen", exact: true }).click();
  await expect(assignment).not.toBeVisible();
  await expect(page.getByRole("main").getByRole("status")).toContainText("1 Auftrag für Jonas Keller");

  const watched = watch(page);
  await page.setViewportSize(PHONE);
  await page.goto(technician.url);
  await page.getByRole("searchbox", { name: "Auftragsreferenz suchen" }).fill("unassigned-reference");
  await expect(page.getByRole("main").getByRole("status")).toContainText("keinen Auftrag");
  await openAssigned(page, repair.reference);
  await page.getByRole("link", { name: "Geht nicht" }).click();
  await expect(page.getByRole("radio")).toHaveCount(1);
  await expect(page.getByRole("radio", { name: "Abgebrochen" })).toBeVisible();
  await page.getByRole("link", { name: "Zurück", exact: true }).click();
  await page.getByRole("link", { name: "Weiter", exact: true }).click();
  await page.getByRole("radio", { name: "Anschluss wiederhergestellt" }).check();
  await page.getByRole("button", { name: "Weiter" }).click();
  const testReference = "  ONT-Test-Ä01  ";
  await page.getByRole("textbox", { name: "Prüfreferenz" }).fill("Ä".repeat(41));
  await expect(page.getByRole("button", { name: "Weiter" })).toBeDisabled();
  await page.getByRole("textbox", { name: "Prüfreferenz" }).fill(testReference);
  await expectAccessible(page, "repair test reference");
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByRole("button", { name: "Fertig" }).click();
  await page.getByRole("link", { name: "Zurück zum Tag" }).click();

  await openAssigned(page, commissioning.reference);
  await expect(page.locator("main")).toContainText("Technikraum West");
  await page.getByRole("link", { name: "Weiter" }).click();
  const upload = page.getByLabel("Gerätedatei auswählen");
  const rejected = Buffer.from('{"password":"synthetic-private-marker"}');
  await upload.setInputFiles({ name: "invalid.json", mimeType: "application/json", buffer: rejected });
  await expect(page.getByRole("main").getByRole("status")).toContainText("kein gültiger Gerätedatensatz");
  await expect(page.getByRole("button", { name: "Weiter" })).toBeDisabled();
  const persisted = await page.evaluate(() => JSON.stringify(sessionStorage));
  expect(persisted).not.toContain("synthetic-private-marker");
  expect(persisted).not.toContain(rejected.toString("base64"));
  const source = readFileSync(resolve(import.meta.dirname, "../../catalog/example-field-work/fixtures/device-record.bin"));
  await upload.setInputFiles({ name: "device-record.bin", mimeType: "application/octet-stream", buffer: source });
  await expect(page.getByRole("main").getByRole("status")).toContainText("Gerätedatensatz übernommen");
  await expect(page.locator("body")).not.toContainText(source.toString("base64"));
  await expectNoSidewaysScroll(page);
  await expectAccessible(page, "commissioning device record");
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByRole("button", { name: "Fertig" }).click();
  await expect(page.getByRole("link", { name: "Zurück zum Tag" })).toBeVisible();
  await expect(page.locator("main")).not.toContainText(source.toString("base64"));
  expect(await page.evaluate(() => JSON.stringify(sessionStorage))).not.toContain(source.toString("base64"));

  await page.getByRole("link", { name: "Zurück zum Tag" }).click();
  await openAssigned(page, inspection.reference);
  await page.getByRole("link", { name: "Weiter" }).click();
  await page.getByRole("radio", { name: "In Ordnung" }).check();
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByRole("textbox", { name: "Begehungsreferenz" }).fill("Record-07");
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByRole("textbox", { name: "Interne Prüfreferenz" }).fill("internal-inspection-marker");
  await page.getByRole("button", { name: "Weiter" }).click();
  await page.getByRole("button", { name: "Fertig" }).click();
  await expect(page.getByRole("link", { name: "Zurück zum Tag" })).toBeVisible();

  for (const job of [repair, commissioning, inspection]) {
    const detail = await body<Schemas["Job"]>(await request.get(`/api/v1/jobs/${job.id}`, { headers: desk }));
    const latest = detail.results.at(-1);
    expect(latest).toBeDefined();
    const response = await request.get(`/api/v1/jobs/${job.id}/results/${latest?.visit_id}`, { headers: desk });
    const result = await body<{ shape: string; data: object }>(response);
    expect(latest?.digest).toBe(`sha256:${createHash("sha256").update(await response.body()).digest("hex")}`);
    if (job.id === repair.id) {
      expect(result.data).toEqual({ outcome_code: "service-restored", test_reference: testReference });
    } else if (job.id === commissioning.id) {
      expect(result.data).toEqual({ record_b64: source.toString("base64"), record_sha256: `sha256:${createHash("sha256").update(source).digest("hex")}` });
      expect(JSON.stringify(detail.visits)).not.toContain(source.toString("base64"));
    } else {
      expect(result.data).toEqual({ observations: [
        { capture: "condition", kind: "choice", value: "intact" },
        { capture: "inspection-reference", kind: "text", value: "Record-07" },
      ] });
      expect(JSON.stringify(result)).not.toContain("internal-inspection-marker");
      const exported = await request.get(`/api/v1/jobs/${job.id}/record/bundle`, { headers: desk });
      await expect(exported).toBeOK();
      // The signed Akte format stores each entry verbatim in the ZIP.
      const archive = await exported.body();
      expect(archive.includes(await response.body())).toBe(true);
      expect(archive.includes(Buffer.from("internal-inspection-marker"))).toBe(false);
    }
  }
  await page.goto(`/desk/auftraege/${commissioning.id}`);
  const resultPanel = page.getByRole("region", { name: "Ergebnis", exact: true });
  await expect(resultPanel).toContainText("Gerätedatensatz erfasst");
  await expect(resultPanel).toContainText("/results/");
  await expect(page.locator("body")).not.toContainText(source.toString("base64"));
  watched.assertClean();
});
