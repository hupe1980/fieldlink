// Drives the playground in a headless Chromium against the real WebAssembly module.
//
// Builds the site into a temporary directory, serves it on a local port and checks
// what a visitor sees, on the playground and in the docs' navigation. Needs `zola`, the module (`just wasm`) and Playwright with its
// Chromium, which is resolved like any package or from NODE_PATH:
//
//   NODE_PATH=/path/to/node_modules node scripts/playground-e2e.mjs [--screenshots <dir>]
//
// Exit status: 0 every check passed, 1 a check failed, 2 Playwright is not available.

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, extname, join, normalize, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

let chromium;
try {
  ({ chromium } = createRequire(import.meta.url)("playwright"));
} catch {
  console.error("❌ Playwright is not installed here. Set NODE_PATH to a node_modules that has it.");
  process.exit(2);
}
if (!existsSync(join(root, "site/static/playground/fieldlink.wasm"))) {
  console.error("❌ site/static/playground/fieldlink.wasm is missing. Run `just wasm`.");
  process.exit(1);
}

const shots = process.argv.includes("--screenshots")
  ? process.argv[process.argv.indexOf("--screenshots") + 1]
  : null;

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".svg": "image/svg+xml",
  ".wasm": "application/wasm",
  ".xml": "application/xml",
  ".txt": "text/plain; charset=utf-8",
};

const out = mkdtempSync(join(tmpdir(), "fieldlink-site-"));

function serve(request, response) {
  const path = normalize(decodeURIComponent(new URL(request.url, "http://x").pathname));
  let file = join(out, path);
  if (!file.startsWith(out + sep) && file !== out) file = out;
  if (existsSync(file) && statSync(file).isDirectory()) file = join(file, "index.html");
  if (!existsSync(file)) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
  response.end(readFileSync(file));
}

const server = createServer(serve);
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
execFileSync("zola", ["--root", "site", "build", "--base-url", origin, "--output-dir", out, "--force"], {
  cwd: root,
  stdio: ["ignore", "ignore", "inherit"],
});

const q = (text) => `‚${text}‘`;
const [OLD, NEW, CUSTOMER] = ["Alten Zähler ablesen", "Neuen Zähler einbauen", "Unterschrift"];
// The sample asks for no signature; a visitor can add one.
const REGISTERS_COMMENT = "# The registers of a job";
const SIGNATURE_STEP = `[[step]]
id    = "customer"
label = "${CUSTOMER}"

  [[step.capture]]
  id     = "signature"
  kind   = "signature"
  label  = "Unterschrift des Kunden"
  unless = "nobody-present"

`;
// Every sentence names its step: two steps ask for a „Zählerstand“.
const MISSING = [
  [OLD, "Zählernummer scannen"],
  [OLD, "Zählerstand"],
  [OLD, "Foto des alten Zählers"],
  [NEW, "Zählernummer scannen"],
  [NEW, "Zählerstand"],
  [NEW, "Foto des neuen Zählers"],
  [NEW, "Eichmarken und Plomben"],
].map(([step, label]) => `${step}: ${q(label)} fehlt.`);
const EXPIRED = `Der Nachweis ${q("Eintrag im Installateurverzeichnis")} ist am 31.12.2027 abgelaufen.`;
const UNSHARP = `${q("Foto des alten Zählers")} ist unscharf.`;
const KEPT = `${OLD}: ${q("Foto des alten Zählers")} wurde trotz Prüfhinweis verwendet (Zählerraum zu dunkel).`;
const HOSTILE = "<img src=x onerror=alert(1)>";

const failures = [];
const browser = await chromium.launch();

async function open(options = {}) {
  const context = await browser.newContext({ locale: "de-DE", ...options });
  const page = await context.newPage();
  const seen = { requests: [], problems: [], dialogs: 0 };
  page.on("request", (request) => seen.requests.push(request.url()));
  page.on("console", (message) => {
    if (message.type() === "error" || message.type() === "warning") seen.problems.push(message.text());
  });
  page.on("pageerror", (error) => seen.problems.push(String(error)));
  page.on("dialog", (dialog) => {
    seen.dialogs += 1;
    dialog.dismiss();
  });
  await page.goto(`${origin}/playground/`);
  await page.locator("#complete .verdict-head").waitFor();
  return { context, page, seen };
}

async function check(name, run) {
  try {
    await run();
    console.log(`✅ ${name}`);
  } catch (error) {
    failures.push(name);
    console.error(`❌ ${name}\n   ${String(error?.message ?? error).split("\n").join("\n   ")}`);
  }
}

/** Waits until the region shows the verdict `word` with exactly these sentences. */
async function verdict(page, region, word, sentences) {
  const read = async () => ({
    word: (await page.locator(`#${region} .verdict-head`).innerText()).trim(),
    sentences: await page.locator(`#${region} .sentences li`).allInnerTexts(),
  });
  const expected = JSON.stringify({ word, sentences });
  const deadline = Date.now() + 3000;
  let actual = await read();
  while (JSON.stringify(actual) !== expected && Date.now() < deadline) {
    await page.waitForTimeout(50);
    actual = await read();
  }
  if (JSON.stringify(actual) !== expected) {
    throw new Error(`expected ${expected}\n   actual   ${JSON.stringify(actual)}`);
  }
}

function same(actual, expected) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    throw new Error(`expected ${JSON.stringify(expected)}\n   actual   ${JSON.stringify(actual)}`);
  }
}

const capture = (page, label) => page.getByRole("group", { name: label, exact: true });

async function edit(page, from, to) {
  const source = page.locator("#source");
  const text = await source.inputValue();
  if (!text.includes(from)) throw new Error(`the sample has no ${from}`);
  await source.fill(text.replace(from, to));
}

const { context, page, seen } = await open({ viewport: { width: 1280, height: 900 } });

await check("default: Ja, and the missing captures in step order", async () => {
  await verdict(page, "eligible", "Ja", []);
  await verdict(page, "complete", "Noch nicht fertig", MISSING);
});

await check("2028-01-12: Nein, the Installateurverzeichnis entry has expired", async () => {
  await page.locator("#on").fill("2028-01-12");
  await verdict(page, "eligible", "Nein", [EXPIRED]);
  await page.locator("#on").fill("2027-01-12");
  await verdict(page, "eligible", "Ja", []);
});

await check("every capture filled: Fertig", async () => {
  await page.locator("#fill").click();
  await verdict(page, "complete", "Fertig", []);
});

await check("a kept photo is complete and shows its mark", async () => {
  const photo = capture(page, "Foto des alten Zählers");
  await photo.getByLabel("scharf").uncheck();
  await verdict(page, "complete", "Noch nicht fertig", [`${OLD}: ${UNSHARP}`]);
  // Beside the control, under the step's own heading, the step is not said again.
  same(await photo.locator(".hint").innerText(), UNSHARP);
  await photo.getByLabel("Trotzdem verwenden").fill("Zählerraum zu dunkel");
  await verdict(page, "complete", "Fertig", [KEPT]);
});

await check("a visit that is not complete shows its mark under the unmet items", async () => {
  const reading = capture(page, "Zählerstand").getByLabel("Zählwerk 1.8.2");
  await reading.fill("");
  await verdict(page, "complete", "Noch nicht fertig", [`${OLD}: ${q("Zählerstand")} fehlt für Zählwerk 1.8.2.`, KEPT]);
  same(await page.locator("#complete .marks li").allInnerTexts(), [KEPT]);
  await reading.fill("1200");
  await verdict(page, "complete", "Fertig", [KEPT]);
  await capture(page, "Foto des alten Zählers").getByLabel("scharf").check();
  await verdict(page, "complete", "Fertig", []);
});

await check("„Niemand anwesend“ is offered with a signature that names it, and waives it", async () => {
  same(await page.locator("#nobody-present").isVisible(), false);
  await edit(page, REGISTERS_COMMENT, SIGNATURE_STEP + REGISTERS_COMMENT);
  await verdict(page, "complete", "Noch nicht fertig", [`${CUSTOMER}: ${q("Unterschrift des Kunden")} fehlt.`]);
  same(await page.locator("#stepper li").count(), 3);
  await page.locator("#nobody-present").check();
  await verdict(page, "complete", "Fertig", []);
  await page.locator("#reset").click();
  await verdict(page, "complete", "Fertig", []);
  same(await page.locator("#nobody-present").isVisible(), false);
});

await check("the same label in two steps is told apart by the step, and the sentence jumps there", async () => {
  await page.getByRole("button", { name: /^Schritt 1/ }).click();
  await capture(page, "Zählerstand").getByLabel("Zählwerk 1.8.2").fill("");
  await page.getByRole("button", { name: /^Schritt 2/ }).click();
  await capture(page, "Zählerstand").getByLabel("Zählwerk 1.8.2").fill("");
  const absent = (step) => `${step}: ${q("Zählerstand")} fehlt für Zählwerk 1.8.2.`;
  await verdict(page, "complete", "Noch nicht fertig", [absent(OLD), absent(NEW)]);
  await page.getByRole("button", { name: absent(OLD) }).click();
  same(await page.locator("#step .step-label").innerText(), OLD);
  await page.locator("#fill").click();
  await verdict(page, "complete", "Fertig", []);
  await page.getByRole("button", { name: /^Schritt 2/ }).click();
});

await check("a compile error shows file, line and sentence and keeps the preview", async () => {
  await edit(page, 'kind    = "choice"', 'kind    = "choise"');
  const error = page.locator("#errors li");
  await error.waitFor({ timeout: 3000 });
  same(await error.locator(".place").innerText(), "jobs/zaehlerwechsel.toml:69");
  same(await error.locator(".sentence").innerText(), `Die Erfassungsart ${q("choise")} gibt es nicht.`);
  same(await page.locator("#job-name").innerText(), "Zählerwechsel Strom");
  same(await page.locator("#stepper li").count(), 2);
  same(await page.locator("#step .step-label").innerText(), NEW);
  await verdict(page, "complete", "Fertig", []);
  await page.locator("#reset").click();
  await page.locator("#errors li").waitFor({ state: "detached", timeout: 3000 });
});

await check("a label that looks like markup is shown as text", async () => {
  await page.locator("#clear").click();
  await page.getByRole("button", { name: /^Schritt 2/ }).click();
  await edit(page, '"Eichmarken und Plomben"', `"${HOSTILE}"`);
  await verdict(page, "complete", "Noch nicht fertig", [...MISSING.slice(0, -1), `${NEW}: ${q(HOSTILE)} fehlt.`]);
  same(await page.locator("#step legend").last().innerText(), HOSTILE);
  same(await page.locator("main img").count(), 0);
  same(seen.dialogs, 0);
  await page.locator("#reset").click();
  await verdict(page, "complete", "Noch nicht fertig", MISSING);
});

await check("offline after load: both answers still follow the inputs", async () => {
  await context.setOffline(true);
  await page.locator("#on").fill("2028-01-12");
  await verdict(page, "eligible", "Nein", [EXPIRED]);
  await page.locator("#fill").click();
  await verdict(page, "complete", "Fertig", []);
  await context.setOffline(false);
});

await check("nothing is requested from another origin", async () => {
  same(
    seen.requests.filter((url) => !url.startsWith(`${origin}/`)),
    [],
  );
  if (!seen.requests.some((url) => url.includes("/playground/fieldlink.wasm"))) {
    throw new Error("the module was never requested");
  }
});

await check("no console message, page error or policy violation", async () => {
  same(seen.problems, []);
});

await context.close();

await check("390 px: a long unbroken label wraps, the page does not scroll sideways", async () => {
  const narrow = await open({ viewport: { width: 390, height: 844 } });
  const long = "Zählerschrankverteilerfeldabdeckung".repeat(5);
  await edit(narrow.page, '"Zählernummer scannen"', `"${long}"`);
  await narrow.page.getByText(`${OLD}: ${q(long)} fehlt.`).first().waitFor({ timeout: 3000 });
  same(await narrow.page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth), 0);
  same(await narrow.page.locator("#sum-complete").evaluate((node) => node.scrollWidth - node.clientWidth), 0);
  await narrow.context.close();
});

await check("docs at 390 px: the navigation is folded above the page, at 1280 px it is the sidebar", async () => {
  const context = await browser.newContext({ viewport: { width: 390, height: 844 } });
  const docs = await context.newPage();
  await docs.goto(`${origin}/docs/cli/`);
  const fold = docs.locator(".docnav.fold details");
  same(await fold.evaluate((node) => node.open), false);
  same(await docs.locator(".docnav.side").isVisible(), false);
  same(await docs.locator("h1").evaluate((node) => node.getBoundingClientRect().top < window.innerHeight), true);
  same(await docs.evaluate(() => document.documentElement.scrollWidth - window.innerWidth), 0);
  await fold.locator("summary").click();
  await fold.getByRole("link", { name: "Golden tests" }).click();
  await docs.waitForURL(`${origin}/docs/golden-tests/`);
  if (shots) {
    mkdirSync(shots, { recursive: true });
    await docs.screenshot({ path: join(shots, "390-docs.png") });
  }
  await docs.setViewportSize({ width: 1280, height: 900 });
  same(await docs.locator(".docnav.side").isVisible(), true);
  same(await docs.locator(".docnav.fold").isVisible(), false);
  await context.close();
});

if (shots) {
  mkdirSync(shots, { recursive: true });
  for (const width of [390, 1280]) {
    for (const colorScheme of ["light", "dark"]) {
      const view = await open({ viewport: { width, height: 900 }, colorScheme });
      const shot = async (state) => {
        await view.page.evaluate(() => window.scrollTo(0, 0));
        const path = join(shots, `${width}-${colorScheme}-${state}`);
        await view.page.screenshot({ path: `${path}.png`, fullPage: true });
        await view.page.screenshot({ path: `${path}-fold.png` });
      };
      await shot("empty");
      await view.page.locator("#on").fill("2028-01-12");
      await verdict(view.page, "eligible", "Nein", [EXPIRED]);
      await edit(view.page, 'kind    = "choice"', 'kind    = "choise"');
      await view.page.locator("#errors li").waitFor();
      await shot("error");
      await view.page.locator("#reset").click();
      await view.page.locator("#fill").click();
      const photo = capture(view.page, "Foto des alten Zählers");
      await photo.getByLabel("scharf").uncheck();
      await photo.getByLabel("Trotzdem verwenden").fill("Zählerraum zu dunkel");
      await verdict(view.page, "complete", "Fertig", [KEPT]);
      await shot("kept");
      await view.context.close();
    }
  }
  console.log(`📸 screenshots in ${shots}`);
}

await browser.close();
server.close();
rmSync(out, { recursive: true, force: true });

if (failures.length) {
  console.error(`❌ ${failures.length} playground check(s) failed`);
  process.exit(1);
}
console.log("✅ the playground works against the real module");
