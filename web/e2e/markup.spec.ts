// A job whose address and customer name are markup: every screen that shows them
// shows the characters, and nothing in them runs.
import { expect, test } from "@playwright/test";
import { assignHauptstrasse, offerPath, settle, startOver, takePackage, watch } from "./support";

const STREET = `<img src=x onerror="window.pwned=1">`;
const NAME = `<script>window.pwned=1</script>B. Beispiel`;

test("markup in a job is text on the list, the job, the Paket and the taken offer", async ({ page }) => {
  const watched = watch(page);
  await startOver(page);
  const session = await page.request.get("/api/v1/dev/session?role=coordinator");
  const { token } = (await session.json()) as { token: string };
  const created = await page.request.post("/api/v1/jobs", {
    headers: { authorization: `Bearer ${token}`, "idempotency-key": "markup-1" },
    data: {
      documents: [
        {
          type: "zaehlerwechsel",
          reference: "XSS-1",
          assets: [],
          due: "2027-01-31",
          site: { street: STREET, house_number: "1", postcode: "48143", town: "Musterstadt" },
          customer: { name: NAME },
          device: { serial: "1ESY1160123456" },
          registers: [{ code: "1.8.0", unit: "kWh" }],
          facts: [],
        },
      ],
    },
  });
  expect(created.ok(), await created.text()).toBe(true);
  const clean = async () => {
    await settle(page);
    expect(await page.evaluate(() => (window as { pwned?: number }).pwned)).toBeUndefined();
    expect(await page.locator("main img, main script").count()).toBe(0);
  };

  await page.goto("/desk/auftraege");
  await expect(page.getByText(STREET, { exact: false }).first()).toBeVisible();
  await clean();
  await page.getByRole("row").nth(1).click();
  await expect(page.getByRole("heading", { level: 1, name: "Auftrag XSS-1" })).toBeVisible();
  await expect(page.getByText(NAME)).toBeVisible();
  await clean();

  await page.goto("/desk/pakete");
  await page.getByRole("link", { name: /Elektro Meier GmbH/ }).click();
  await expect(page.getByText(STREET)).toBeVisible();
  await clean();
  await page.getByRole("button", { name: "Abrufen" }).click();
  await expect(page.getByText(/^Abgerufen am/)).toBeVisible();

  await page.goto(await offerPath(page));
  await clean();
  await page.getByRole("button", { name: "Paket annehmen" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Annehmen" }).click();
  await expect(page.locator("#offer-outcome")).toContainText("Angenommen");
  await expect(page.getByText(NAME)).toBeVisible();
  await clean();
  watched.assertClean();
});

const SCAN = `<img src=x onerror="window.pwned=1">1ESY1160777001`;
const NOTE = `<script>window.pwned=1</script>hinter <b>Rohr</b>`;
const ABO = `<svg onload="window.pwned=1">Abrechnung`;

test("markup in a scan, a note and a subscription's name is text on the Desk and in the workspace", async ({ page }) => {
  const watched = watch(page);
  await takePackage(page);
  // Asked from the page, as a client of the interface would: the answers are the service's or the mock's.
  type Ask = { method?: string; token?: string; json?: unknown; photo?: string; retake?: number; key?: string };
  const ask = <T,>(path: string, options: Ask = {}) =>
    page.evaluate(
      async ([url, { method, token, json, photo, retake, key }]) => {
        const headers: Record<string, string> = {};
        if (token) headers.authorization = `Bearer ${token}`;
        if (key) headers["idempotency-key"] = key;
        let body: BodyInit | undefined;
        if (photo) {
          headers["content-type"] = "image/jpeg";
          const sample = await (await fetch(`/api/v1/dev/sample-photos/${photo}`)).blob();
          body = sample;
          const again = retake ? await (await fetch(`/api/v1/dev/sample-photos/${photo}`)).blob() : sample;
          const same = async (one: Blob, other: Blob) => {
            const [left, right] = [new Uint8Array(await one.arrayBuffer()), new Uint8Array(await other.arrayBuffer())];
            return left.length === right.length && left.every((byte, at) => byte === right[at]);
          };
          if (retake && !(await same(sample, again))) {
            // The mock hands out another picture each time by itself.
            body = again;
          } else if (retake) {
            // A retake is another picture: the same motif moved a few pixels and encoded anew.
            const bitmap = await createImageBitmap(sample);
            const canvas = document.createElement("canvas");
            canvas.width = bitmap.width;
            canvas.height = bitmap.height;
            const context = canvas.getContext("2d");
            context?.drawImage(bitmap, 0, 0);
            context?.drawImage(bitmap, retake * 3, retake * 3);
            body = await new Promise<Blob>((resolve) => canvas.toBlob((blob) => resolve(blob ?? sample), "image/jpeg", 0.92));
          }
        } else if (json !== undefined) {
          headers["content-type"] = "application/json";
          body = JSON.stringify(json);
        }
        const response = await fetch(url, { method: method ?? "GET", headers, ...(body ? { body } : {}) });
        const text = await response.text();
        if (!response.ok) throw new Error(`${method ?? "GET"} ${url}: ${response.status} ${text}`);
        return (text ? JSON.parse(text) : null) as unknown;
      },
      [path, options] as const,
    ) as Promise<T>;
  const session = async (role: string) => (await ask<{ token: string }>(`/api/v1/dev/session?role=${role}`)).token;

  // The firm's office gives Jonas Hauptstraße; he exchanges the meter with two registers.
  const monteur = await assignHauptstrasse(page);
  const day = await ask<{ buildings: { jobs: { id: string; serial: string | null }[] }[] }>("/api/v1/field/jobs", { token: monteur });
  const jobs = day.buildings.flatMap((building) => building.jobs);
  let job = jobs[0];
  for (const candidate of jobs) {
    const detail = await ask<{ registers: unknown[] }>(`/api/v1/field/jobs/${candidate.id}`, { token: monteur });
    if (detail.registers.length === 2) job = candidate;
  }
  if (!job) throw new Error("no job assigned");
  const visit = await ask<{ id: string }>(`/api/v1/field/jobs/${job.id}/visit`, { method: "POST", token: monteur, json: {} });
  const upload = (capture: string, photo: string, retake = 0) =>
    ask<{ digest: string; may_keep: boolean; sharp: boolean }>(`/api/v1/field/visits/${visit.id}/photos/${capture}`, { method: "PUT", token: monteur, photo, retake });
  const old = await upload("old-photo", "alt-zaehler.jpg");
  // The same file again is no retake; the third different picture may be kept.
  const first = await upload("new-photo", "neu-zaehler-unscharf.jpg");
  expect((await upload("new-photo", "neu-zaehler-unscharf.jpg")).may_keep).toBe(false);
  await upload("new-photo", "neu-zaehler-unscharf.jpg", 1);
  const kept = await upload("new-photo", "neu-zaehler-unscharf.jpg", 2);
  expect([first.sharp, kept.sharp, kept.may_keep]).toEqual([false, false, true]);
  await ask(`/api/v1/field/visits/${visit.id}/submit`, {
    method: "POST",
    token: monteur,
    json: {
      captures: {
        "old-serial": { kind: "scan", value: job.serial, entered: "typed" },
        "old-reading": { kind: "reading", values: { "1.8.1": "45210.5", "1.8.2": "1200" } },
        "old-photo": { kind: "photo", digest: old.digest, kept: null },
        "new-serial": { kind: "scan", value: SCAN, entered: "scanned" },
        "new-reading": { kind: "reading", values: { "1.8.1": "0", "1.8.2": "0" } },
        "new-photo": { kind: "photo", digest: kept.digest, kept: { reason: "other", note: NOTE } },
        marks: { kind: "choice", option: "intact" },
      },
    },
  });
  await ask("/api/v1/subscriptions", {
    method: "POST",
    token: await session("coordinator"),
    json: { name: ABO, url: `${new URL(page.url()).origin}/api/v1/dev/sink`, filters: [{ prefix: { type: "de.fieldlink." } }] },
  });

  const clean = async () => {
    await settle(page);
    expect(await page.evaluate(() => (window as { pwned?: number }).pwned)).toBeUndefined();
    expect(await page.locator("main script, main svg[onload], main b, main img:not(.photo)").count()).toBe(0);
  };

  // The Desk: Eingang's row, the job's page with its evidence, the subscriptions.
  await page.goto("/desk");
  await expect(page.getByText(NOTE, { exact: false }).first()).toBeVisible();
  await clean();
  await page.getByRole("link", { name: "Ansehen" }).first().click();
  await expect(page.getByRole("heading", { level: 1, name: /^Auftrag / })).toBeVisible();
  await expect(page.getByText(SCAN, { exact: false }).first()).toBeVisible();
  await expect(page.getByText(NOTE, { exact: false }).first()).toBeVisible();
  await clean();
  await page.goto("/desk/abos");
  await expect(page.getByText(ABO)).toBeVisible();
  await clean();
  await page.getByText(ABO).click();
  await expect(page.getByRole("heading", { level: 1, name: ABO })).toBeVisible();
  await clean();

  // The firm's workspace shows the same visit.
  await page.goto(`/f#${await session("firm")}`);
  await page.getByRole("link", { name: "Hauptstraße", exact: true }).click();
  await page.goto(`${page.url().split("?")[0]}?auftrag=${job.id}`);
  await expect(page.getByText(SCAN, { exact: false }).first()).toBeVisible();
  await expect(page.getByText(NOTE, { exact: false }).first()).toBeVisible();
  await clean();
  watched.assertClean();
});

test("markup in a line objection and an answer is text on the statements and in Eingang", async ({ page }) => {
  const watched = watch(page);
  const NOTE = `<img src=x onerror="window.pwned=1">Preis`;
  const ANSWER = `<script>window.pwned=1</script>Antwort`;
  await startOver(page);
  const played = await page.request.post("/api/v1/dev/play", { data: { until: "accepted" } });
  const { statement_id: statement } = (await played.json()) as { statement_id: string };
  const firm = ((await (await page.request.get("/api/v1/dev/session?role=firm")).json()) as { token: string }).token;
  const lines = (await (await page.request.get(`/api/v1/firm/statements/${statement}/lines`, { headers: { authorization: `Bearer ${firm}` } })).json()) as { items: { key: string }[] };
  const objected = await page.request.post(`/api/v1/firm/statements/${statement}/objections`, {
    headers: { authorization: `Bearer ${firm}` },
    data: { line_key: lines.items[0]?.key ?? null, reason: "other", note: NOTE },
  });
  expect(objected.ok(), await objected.text()).toBe(true);
  const { id } = (await objected.json()) as { id: string };
  const coordinator = ((await (await page.request.get("/api/v1/dev/session?role=coordinator")).json()) as { token: string }).token;
  const answered = await page.request.post(`/api/v1/statements/${statement}/objections/${id}/answer`, { headers: { authorization: `Bearer ${coordinator}` }, data: { text: ANSWER } });
  expect(answered.ok(), await answered.text()).toBe(true);
  const clean = async () => {
    await settle(page);
    expect(await page.evaluate(() => (window as { pwned?: number }).pwned)).toBeUndefined();
    expect(await page.locator("main img, main script").count()).toBe(0);
  };

  await page.goto(`/desk/abrechnung/${statement}`);
  await expect(page.getByText(NOTE)).toBeVisible();
  await expect(page.getByText(ANSWER)).toBeVisible();
  await clean();
  await page.goto("/desk");
  await expect(page.getByText(/^Widerspruch von Elektro Meier GmbH/)).toBeVisible();
  await clean();
  await page.goto(`/f/abrechnung/${statement}#${firm}`);
  await expect(page.getByText(NOTE)).toBeVisible();
  await expect(page.getByText(ANSWER)).toBeVisible();
  await clean();
  watched.assertClean();
});
