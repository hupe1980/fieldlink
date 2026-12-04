// Drives the Akte verifier in a headless Chromium: the docs site's page and the saved
// single file, against the sample bundles and their changed copies.
//
// Needs `just site` first (the module, the single file and the sample bundles), `cargo` for the test bundles, and Playwright with its Chromium and
// axe-core, resolved like any package or from NODE_PATH:
//
//   NODE_PATH=/path/to/node_modules node scripts/verifier-e2e.mjs
//
// Exit status: 0 every check passed, 1 a check failed, 2 Playwright is not available.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, extname, join, normalize, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);

let chromium;
let axeSource;
try {
  ({ chromium } = require("playwright"));
  axeSource = readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");
} catch {
  console.error("❌ Playwright or axe-core is not installed here. Set NODE_PATH to a node_modules that has both.");
  process.exit(2);
}

const pruefen = join(root, "site/static/pruefen");
for (const file of [join(pruefen, "fieldlink-pruefen.html"), join(pruefen, "beispiel-akte.zip"), join(root, "site/static/playground/fieldlink.wasm")]) {
  if (!existsSync(file)) {
    console.error(`❌ ${file} is missing. Run \`just site\`.`);
    process.exit(1);
  }
}

const work = mkdtempSync(join(tmpdir(), "fieldlink-verifier-"));
const site = join(work, "site");
const testKey = execFileSync("cargo", ["run", "-q", "-p", "xtask", "--", "sample-record", "--test", work], { cwd: root })
  .toString()
  .match(/fingerprint is ([0-9a-f ]+)/)[1]
  .trim();

let failures = 0;
function check(ok, what) {
  if (ok) {
    console.log(`✅ ${what}`);
  } else {
    failures += 1;
    console.error(`❌ ${what}`);
  }
}

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".svg": "image/svg+xml",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".zip": "application/zip",
};

const server = createServer((request, response) => {
  const path = normalize(decodeURIComponent(new URL(request.url, "http://x").pathname));
  let file = join(site, path);
  if (!file.startsWith(site + sep) && file !== site) file = site;
  if (existsSync(file) && statSync(file).isDirectory()) file = join(file, "index.html");
  if (!existsSync(file)) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
  response.end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const base = `http://127.0.0.1:${server.address().port}`;
// The site built for this address, so its own origin is the page's.
execFileSync("zola", ["--root", "site", "build", "--base-url", base, "--output-dir", site, "--force"], {
  cwd: root,
  stdio: ["ignore", "ignore", "inherit"],
});

// ── ZIP helpers: the entries of a stored archive, and an archive written anew ──

const CRC = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) crc = CRC[(crc ^ byte) & 0xff] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}

function entries(zip) {
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength);
  const end = zip.length - 22;
  const count = view.getUint16(end + 10, true);
  let at = view.getUint32(end + 16, true);
  const out = [];
  for (let i = 0; i < count; i += 1) {
    const size = view.getUint32(at + 20, true);
    const nameLength = view.getUint16(at + 28, true);
    const name = new TextDecoder().decode(zip.subarray(at + 46, at + 46 + nameLength));
    const local = view.getUint32(at + 42, true);
    const start = local + 30 + nameLength;
    out.push({ name, data: zip.subarray(start, start + size), dataAt: start, headerAt: local, centralAt: at });
    at += 46 + nameLength;
  }
  return out;
}

function write(files, method = 0) {
  const parts = [];
  const central = [];
  let offset = 0;
  for (const { name, data } of files) {
    const nameBytes = new TextEncoder().encode(name);
    const header = (signature, extra) => {
      const b = Buffer.alloc(extra);
      b.writeUInt32LE(signature, 0);
      return b;
    };
    const local = header(0x04034b50, 30);
    local.writeUInt16LE(10, 4);
    local.writeUInt16LE(method, 8);
    local.writeUInt16LE(0x21, 12);
    local.writeUInt32LE(crc32(data), 14);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBytes.length, 26);
    const entry = header(0x02014b50, 46);
    entry.writeUInt16LE(10, 4);
    entry.writeUInt16LE(10, 6);
    entry.writeUInt16LE(method, 10);
    entry.writeUInt16LE(0x21, 14);
    entry.writeUInt32LE(crc32(data), 16);
    entry.writeUInt32LE(data.length, 20);
    entry.writeUInt32LE(data.length, 24);
    entry.writeUInt16LE(nameBytes.length, 28);
    entry.writeUInt32LE(offset, 42);
    parts.push(local, nameBytes, data);
    central.push(entry, nameBytes);
    offset += 30 + nameBytes.length + data.length;
  }
  const directory = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, directory, end]);
}

const sample = readFileSync(join(pruefen, "beispiel-akte.zip"));
const changedSample = readFileSync(join(pruefen, "beispiel-akte-veraendert.zip"));

function changedIn(name) {
  const copy = Buffer.from(sample);
  const entry = entries(copy).find((e) => e.name === name || e.name.startsWith(name));
  // A character inside a value, so a JSON file stays JSON.
  const at = entry.dataAt + Math.floor(entry.data.length / 2);
  copy[at] = copy[at] === 0x41 ? 0x42 : 0x41;
  return { file: copy, name: entry.name };
}

// ── The page ──

const browser = await chromium.launch();

async function verify(page, buffer, name = "record.zip") {
  // Playwright hands over at most 50 MB in memory; larger ones go through a file.
  const files = buffer.length > 40 * 1024 * 1024
    ? (writeFileSync(join(work, name), buffer), join(work, name))
    : { name, mimeType: "application/zip", buffer };
  // The verdict before is cleared first: a new one is waited for, never the old read.
  await page.evaluate(() => {
    document.getElementById("result").hidden = true;
    document.getElementById("refusal").hidden = true;
    document.getElementById("verdict-text").textContent = "";
  });
  await page.locator("#bundle").setInputFiles(files);
  await page.locator("#result:not([hidden]), #refusal:not([hidden])").first().waitFor();
  return {
    verdict: (await page.locator("#verdict-text").textContent()) ?? "",
    mark: (await page.locator("#verdict-mark").textContent()) ?? "",
    refusal: (await page.locator("#refusal").isVisible()) ? await page.locator("#refusal").textContent() : null,
  };
}

{
  const context = await browser.newContext();
  const page = await context.newPage();
  const requests = [];
  page.on("request", (request) => requests.push(request.url()));
  const dialogs = [];
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    dialog.dismiss();
  });
  await page.goto(`${base}/pruefen/`);
  await page.waitForFunction(() => performance.getEntriesByType("resource").some((e) => e.name.endsWith(".wasm")));
  await page.waitForTimeout(300);
  check((await page.locator("html").getAttribute("lang")) === "de", "the page is German");
  const loaded = requests.length;

  const ok = await verify(page, sample);
  check(ok.verdict.startsWith("Gültig, aber mit dem Entwicklungsschlüssel signiert"), `the sample is valid: ${ok.verdict}`);
  const results = await page.locator("#files td:nth-child(3)").allTextContents();
  check(results.length > 5 && results.every((text) => text.includes("stimmt")), "every file „stimmt“");
  for (const id of ["#a-allowed", "#a-done", "#a-owed"]) {
    check(((await page.locator(id).textContent()) ?? "").length > 10, `the answer ${id} is shown`);
  }
  check(((await page.locator("#fingerprint").textContent()) ?? "").includes(" "), "the fingerprint in groups");

  const changed = await verify(page, changedSample);
  check(changed.verdict.startsWith("Ungültig: Die Prüfsumme von photos/sha256-"), `a changed photo names it: ${changed.verdict}`);
  for (const target of ["results/", "record.json", "manifest.json", "signature.json"]) {
    const { file, name } = changedIn(target);
    const v = await verify(page, file);
    const named = v.verdict.includes(name) || v.verdict.includes("Signatur") || v.verdict.includes("Inhaltsverzeichnis");
    check(v.verdict.startsWith("Ungültig") && named, `a byte changed in ${name}: ${v.verdict}`);
  }
  // A file added, removed and renamed, the archive rewritten around the same manifest.
  const files = entries(sample).map(({ name, data }) => ({ name, data: Buffer.from(data) }));
  const added = await verify(page, write([...files, { name: "extra.txt", data: Buffer.from("x") }].sort((a, b) => (a.name < b.name ? -1 : 1))));
  check(added.verdict === "Ungültig: extra.txt gehört nicht in eine Akte.", `a file added: ${added.verdict}`);
  const removed = await verify(page, write(files.filter((f) => f.name !== "record.html")));
  check(removed.verdict === "Ungültig: record.html fehlt.", `a file removed: ${removed.verdict}`);
  const renamed = await verify(page, write(files.map((f) => (f.name === "record.html" ? { ...f, name: "record2.html" } : f))));
  check(renamed.verdict.includes("record"), `a file renamed: ${renamed.verdict}`);

  // Keys: the development key stays the development key; a test key is compared.
  const devKeys = JSON.stringify({ keys: [{ kid: "8eb75fb864d6efe8dbbc3dd43355c2d4", alg: "Ed25519", public_key: "", valid_from: "2026-01-01", valid_until: null, development: true }] });
  await page.locator("#keys").fill(devKeys);
  check((await verify(page, sample)).verdict.includes("Entwicklungsschlüssel"), "the development key pasted is still the development key");
  const testBundle = readFileSync(join(work, "testkey.zip"));
  await page.locator("#keys").fill(testKey);
  const trusted = await verify(page, testBundle);
  check(trusted.verdict.startsWith("Gültig. Signiert mit dem veröffentlichten Schlüssel") && trusted.mark === "✓", `the published key: ${trusted.mark} ${trusted.verdict}`);
  await page.locator("#keys").fill("0000 0000 0000 0000 0000 0000 0000 0000");
  const unknown = await verify(page, testBundle);
  check(unknown.verdict.startsWith("Nicht bestätigt: Die Signatur stimmt") && unknown.mark === "✗", `another key: ${unknown.mark} ${unknown.verdict}`);
  await page.locator("#keys").fill("");
  const none = await verify(page, testBundle);
  check(none.verdict.startsWith("Signatur stimmt; ob der Schlüssel der Stadtwerke gehört, ist nicht geprüft.") && none.mark === "!", `no key: ${none.mark} ${none.verdict}`);

  // What is no bundle is refused, and the page stays usable.
  check((await verify(page, Buffer.from("hello"), "text.txt")).verdict.startsWith("Ungültig: Die Datei ist keine Akte"), "a text file is refused");
  check((await verify(page, write([{ name: "a.txt", data: Buffer.from("abc") }], 8))).verdict.includes("komprimiert"), "a deflated entry is refused");
  check((await verify(page, write([{ name: "../x", data: Buffer.from("x") }]))).verdict.includes("nicht erlaubt"), "a name that leaves the archive is refused");
  const large = await verify(page, Buffer.alloc(64 * 1024 * 1024 + 1), "too-large.zip");
  check(large.refusal === "Die Datei ist größer als 64 MB.", `a file above 64 MB: ${large.refusal}`);
  check((await verify(page, sample)).verdict.startsWith("Gültig"), "the page still works afterwards");

  // Markup is text.
  const markup = await verify(page, readFileSync(join(work, "markup.zip")));
  const job = (await page.locator("#job").textContent()) ?? "";
  check(markup.verdict.startsWith("Gültig") && job.includes("<script>"), "markup in the reference is shown as text");
  check(dialogs.length === 0, "no script of a bundle ran");

  check(requests.length === loaded, `no request after the module loaded (${requests.length - loaded})`);

  // Accessibility in both appearances, with a verdict shown: axe is injected in a
  // context of its own, which may lift the page's policy for the checker alone.
  for (const scheme of ["light", "dark"]) {
    const audit = await browser.newContext({ bypassCSP: true, colorScheme: scheme });
    const audited = await audit.newPage();
    await audited.goto(`${base}/pruefen/`);
    await audited.waitForTimeout(300);
    await verify(audited, sample);
    await audited.addScriptTag({ content: axeSource });
    const violations = await audited.evaluate(async () => (await window.axe.run()).violations.map((v) => `${v.id} (${v.nodes.length})`));
    check(violations.length === 0, `axe in ${scheme}: ${violations.join(", ") || "none"}`);
    await audit.close();
  }
  await page.reload();
  await page.waitForTimeout(300);
  const focused = [];
  for (let i = 0; i < 40; i += 1) {
    await page.keyboard.press("Tab");
    focused.push(await page.evaluate(() => document.activeElement?.id ?? ""));
  }
  check(["bundle", "keys", "keys-file"].every((id) => focused.includes(id)), `the keyboard reaches the file button and the keys field: ${[...new Set(focused)].join(" ")}`);
  await context.close();
}

// The 20 MB bundle on the profile: four times slower. The bytes reach the page
// first, untimed; then the page's own work, from the drop to the verdict, is timed in
// the page.
{
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.goto(`${base}/pruefen/`);
  await page.waitForFunction(() => performance.getEntriesByType("resource").some((e) => e.name.endsWith(".wasm")));
  await page.waitForTimeout(500);
  const large = readFileSync(join(work, "large.zip"));
  await page.evaluate(async (url) => {
    window.__large = new Uint8Array(await (await fetch(url)).arrayBuffer());
  }, `data:application/zip;base64,${large.toString("base64")}`).catch(async () => {
    // A data address of 20 MB may be refused; hand the bytes over in parts instead.
    await page.evaluate(() => { window.__parts = []; });
    for (let at = 0; at < large.length; at += 4 * 1024 * 1024) {
      await page.evaluate((part) => window.__parts.push(Uint8Array.from(atob(part), (c) => c.charCodeAt(0))), large.subarray(at, at + 4 * 1024 * 1024).toString("base64"));
    }
    await page.evaluate(() => { window.__large = new Blob(window.__parts); });
  });
  const cdp = await context.newCDPSession(page);
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  const ms = await page.evaluate(async () => {
    const file = new File([window.__large], "large.zip", { type: "application/zip" });
    const transfer = new DataTransfer();
    transfer.items.add(file);
    const before = document.querySelector("#verdict-text").textContent;
    document.querySelector("#verdict-text").textContent = "";
    const started = performance.now();
    document.querySelector("#drop").dispatchEvent(new DragEvent("drop", { dataTransfer: transfer, bubbles: true, cancelable: true }));
    while (document.querySelector("#verdict-text").textContent === "") {
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
    return { ms: performance.now() - started, verdict: document.querySelector("#verdict-text").textContent, before };
  });
  check(ms.verdict.startsWith("Gültig") && ms.ms <= 3000, `a ${(large.length / 1048576).toFixed(1)} MB bundle in ${(ms.ms / 1000).toFixed(2)} s (≤ 3 s at 4× CPU): ${ms.verdict}`);
  await context.close();
}

// Without WebAssembly the page says so.
{
  const plain = await browser.newContext();
  await plain.addInitScript(() => {
    delete globalThis.WebAssembly;
  });
  const page = await plain.newPage();
  await page.goto(`${base}/pruefen/`);
  await page.locator("#refusal:not([hidden])").waitFor();
  check((await page.locator("#refusal").textContent()) === "Dieser Browser kann die Prüfung nicht ausführen (WebAssembly fehlt).", "a browser without WebAssembly is told");
  await plain.close();
}

// A module that has no memory for the file, or gives no verdict, is a refusal.
for (const failing of ["fl_alloc", "fl_verify"]) {
  const context = await browser.newContext();
  await context.addInitScript((name) => {
    const instantiate = WebAssembly.instantiate;
    WebAssembly.instantiate = async (...args) => {
      const { module, instance } = await instantiate(...args);
      const exports = { ...instance.exports, [name]: name === "fl_alloc" ? () => 0 : () => 0n };
      return { module, instance: { exports } };
    };
  }, failing);
  const page = await context.newPage();
  await page.goto(`${base}/pruefen/`);
  await page.waitForTimeout(1000);
  const answer = await verify(page, sample);
  check(answer.refusal?.startsWith("Für diese Datei reicht der Speicher der Prüfung nicht."), `${failing} without an answer is refused: ${answer.refusal}`);
  await context.close();
}

// The single file from disk with the network blocked.
{
  const single = join(pruefen, "fieldlink-pruefen.html");
  const html = readFileSync(single, "utf8");
  const module = readFileSync(join(root, "site/static/playground/fieldlink.wasm"));
  const stated = html.match(/id="module-digest">([0-9a-f]{64})</)[1];
  const embedded = Buffer.from(html.match(/id="module">([^<]+)</)[1], "base64");
  const digest = createHash("sha256").update(embedded).digest("hex");
  check(digest === stated && digest === createHash("sha256").update(module).digest("hex"), "the single file's module hashes to its stated digest and to the site's");
  const context = await browser.newContext({ offline: true });
  await context.route("http*://**", (route) => route.abort());
  const page = await context.newPage();
  await page.goto(pathToFileURL(single).href);
  await page.waitForTimeout(500);
  check((await verify(page, sample)).verdict.startsWith("Gültig, aber mit dem Entwicklungsschlüssel"), "the single file verifies the sample offline");
  check((await verify(page, changedSample)).verdict.startsWith("Ungültig: Die Prüfsumme von photos/"), "the single file refuses the changed copy");
  await context.close();
}

// The bundle's own page, unpacked, offline and without script.
{
  const dir = mkdtempSync(join(work, "unpacked-"));
  for (const { name, data } of entries(sample)) {
    const path = join(dir, name);
    execFileSync("mkdir", ["-p", dirname(path)]);
    writeFileSync(path, data);
  }
  const context = await browser.newContext({ javaScriptEnabled: false, offline: true });
  const page = await context.newPage();
  await page.goto(pathToFileURL(join(dir, "record.html")).href);
  const text = (await page.locator("dl.answers").textContent()) ?? "";
  check(text.includes("Durfte er?") && text.includes("Erledigt?") && text.includes("Was ist geschuldet?"), "the unpacked page shows the three answers");
  const images = await page.locator("img").evaluateAll((all) => all.map((img) => img.complete && img.naturalWidth > 0));
  check(images.length >= 2 && images.every(Boolean), `the unpacked page shows its photos (${images.length})`);
  await context.close();
  // Its markup is text there too.
  const markupDir = mkdtempSync(join(work, "markup-"));
  for (const { name, data } of entries(readFileSync(join(work, "markup.zip")))) {
    const path = join(markupDir, name);
    execFileSync("mkdir", ["-p", dirname(path)]);
    writeFileSync(path, data);
  }
  const scripted = await browser.newContext({ offline: true });
  const markupPage = await scripted.newPage();
  let ran = false;
  markupPage.on("dialog", (dialog) => {
    ran = true;
    dialog.dismiss();
  });
  await markupPage.goto(pathToFileURL(join(markupDir, "record.html")).href);
  check(!ran && ((await markupPage.locator("h1").textContent()) ?? "").includes("<script>"), "markup on the unpacked page is text and runs nothing");
  await scripted.close();
}

// Budgets.
{
  const script = readFileSync(join(root, "site/static/pruefen/verify.js"));
  const gzip = gzipSync(script, { level: 9 }).length;
  check(gzip <= 20 * 1024, `verify.js ${gzip} B gzipped (≤ 20 kB)`);
  const module = readFileSync(join(root, "site/static/playground/fieldlink.wasm"));
  const brotli = brotliCompressSync(module, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length;
  check(brotli <= 160 * 1024, `the module ${brotli} B brotli (≤ 160 kB)`);
}

await browser.close();
server.close();
rmSync(work, { recursive: true, force: true });
if (failures > 0) {
  console.error(`❌ ${failures} checks failed`);
  process.exit(1);
}
console.log("✅ the verifier holds");
