// The budget guard on two builds made from the fixture manifest: one within its
// budgets, one whose Einsatz entry is too heavy.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { chunksOf, measure, measureChunks, report } from "./budget.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const MANIFEST = join(here, "fixtures", "budget", "manifest.json");
const CHUNKS = join(here, "fixtures", "budget", "chunks.json");
const run = (dist) => spawnSync(process.execPath, [join(here, "budget.mjs"), dist], { encoding: "utf8" });

/** A build directory with the fixture manifest and files of the given sizes; random text barely compresses. */
function build(sizes, manifest = MANIFEST) {
  const dist = mkdtempSync(join(tmpdir(), "fieldlink-budget-"));
  mkdirSync(join(dist, ".vite"));
  mkdirSync(join(dist, "assets"));
  cpSync(manifest, join(dist, ".vite", "manifest.json"));
  for (const [file, bytes] of Object.entries(sizes)) writeFileSync(join(dist, "assets", file), `export default "${randomBytes(bytes).toString("base64")}";\n`);
  return dist;
}
const within = build({ "index.js": 8000, "offer.js": 2000, "termin.js": 2000, "einsatz.js": 4000, "shared.js": 3000, "camera.js": 1000, "en.js": 300_000 });
const over = build({ "index.js": 8000, "offer.js": 2000, "termin.js": 2000, "einsatz.js": 170_000, "shared.js": 3000, "camera.js": 1000, "en.js": 1000 });
const fixture = (name) => (name === "within" ? within : over);

test("an entry's script is itself and its static imports, each once, and nothing loaded on demand", () => {
  const manifest = JSON.parse(readFileSync(MANIFEST, "utf8"));
  assert.deepEqual(chunksOf(manifest, "einsatz.html").sort(), ["assets/camera.js", "assets/einsatz.js", "assets/shared.js"]);
  assert.deepEqual(chunksOf(manifest, "offer.html").sort(), ["assets/camera.js", "assets/offer.js", "assets/shared.js"]);
});

test("a build within its budgets passes, although what it loads on demand is far heavier", () => {
  const rows = measure(fixture("within"));
  assert.equal(rows.every((row) => row.ok), true);
  const { ok, lines } = report(fixture("within"), undefined, null);
  assert.equal(ok, true);
  assert.match(lines.join("\n"), /✓ offer\.html: .* budget 120\.0 kB/);
  assert.match(lines.join("\n"), /✓ termin\.html: .* budget 120\.0 kB/);
  assert.match(lines.join("\n"), /✓ einsatz\.html: .* budget 150\.0 kB/);
  assert.match(lines.join("\n"), /✓ index\.html: .* budget 250\.0 kB/);
});

test("an entry above its budget fails the run and is named", () => {
  const { ok, lines } = report(fixture("over"), undefined, null);
  assert.equal(ok, false);
  assert.match(lines.join("\n"), /✓ offer\.html/);
  assert.match(lines.join("\n"), /✗ einsatz\.html/);
  const result = run(fixture("over"));
  assert.equal(result.status, 1);
  assert.match(result.stderr, /more script before its first screen/);
});

test("a build without the entry, or no build at all, fails", () => {
  assert.equal(report(fixture("within"), { "missing.html": 1 }, null).ok, false);
  assert.equal(run(join(here, "fixtures", "budget")).status, 1);
});

const routes = {
  abnahme: { budget: 60_000, routes: { "src/routes/desk/abnahme.tsx": "src/routes/desk.tsx" } },
  abrechnung: { budget: 60_000, routes: { "src/routes/desk/abrechnung/index.tsx": "src/routes/desk.tsx", "src/routes/desk/abrechnung/$id.tsx": "src/routes/desk.tsx" } },
};

test("a route chunk counts itself and what it imports, not the main entry nor its frame, and fails above its budget", () => {
  const sizes = { "index.js": 9000, "shared.js": 9000, "desk.js": 9000, "shell.js": 30_000, "table.js": 8000, "abnahme.js": 5000, "abrechnung.js": 4000 };
  const within = build({ ...sizes, "statement.js": 4000 }, CHUNKS);
  const [abnahme, abrechnung] = measureChunks(within, routes);
  assert.equal(abnahme.files, 2, "the shell of the frame is not counted");
  assert.equal(abrechnung.files, 3, "the table both routes import is counted once");
  assert.equal(abnahme.ok && abrechnung.ok, true);
  const over = build({ ...sizes, "statement.js": 60_000 }, CHUNKS);
  const rows = measureChunks(over, routes);
  assert.deepEqual(rows.map((row) => row.ok), [true, false]);
  const { ok, lines } = report(over, { "index.html": 250_000 }, routes);
  assert.equal(ok, false);
  assert.match(lines.join("\n"), /✗ chunk abrechnung: adds .* budget 60\.0 kB/);
});

test("a named route the build lacks fails", () => {
  const dist = build({ "index.js": 10, "shared.js": 10, "desk.js": 10, "shell.js": 10, "table.js": 10, "abnahme.js": 10, "abrechnung.js": 10, "statement.js": 10 }, CHUNKS);
  assert.equal(measureChunks(dist, { gone: { budget: 1, routes: { "src/routes/gone.tsx": "src/routes/desk.tsx" } } })[0].ok, false);
});
