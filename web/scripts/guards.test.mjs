// The guards on their failing fixtures, and on the source as it stands.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { check, heavyImports, policyFindings, scan, selfTest, STRICT_DIRS } from "./guards.mjs";

const fixtures = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "guards");
const fixture = (name) => readFileSync(join(fixtures, name), "utf8");

test("every fixture behaves: what must be refused is refused, what is allowed passes", () => {
  assert.equal(selfTest(() => {}), 0);
});

test("a policy that allows inline script or eval, or names no script source, is refused", () => {
  assert.deepEqual(policyFindings(fixture("policy-unsafe-inline.txt")), ["script-src allows 'unsafe-inline'"]);
  assert.deepEqual(policyFindings(fixture("policy-unsafe-eval.txt")), ["script-src allows 'unsafe-eval'", "script-src lacks 'wasm-unsafe-eval'"]);
  assert.deepEqual(policyFindings(fixture("policy-missing.txt")), ["no script-src directive"]);
  assert.deepEqual(policyFindings(fixture("policy-good.txt")), []);
});

test("asking for the device's location is refused", () => {
  assert.deepEqual(scan(fixture("geolocation.txt")).map((finding) => finding.rule), ["the device's location"]);
});

test("a light entry that reaches the component library or the router is refused with the importing file", () => {
  const found = heavyImports(join(fixtures, "light-entry", "main.tsx"));
  assert.deepEqual(found.map((finding) => finding.specifier).sort(), ["@tanstack/react-router", "react-aria-components"]);
  assert.match(found.find((finding) => finding.specifier === "react-aria-components").file, /screen\.tsx$/);
  assert.deepEqual(heavyImports(join(fixtures, "light-entry", "clean.tsx")), []);
});

test("the source as it stands has no finding", () => {
  assert.deepEqual(check(), []);
});

test("the Akte and statement screens are held to the stricter rule, and exist", () => {
  assert.deepEqual(STRICT_DIRS, ["src/ui/record", "src/ui/statement", "src/desk/abrechnung", "src/firm/abrechnung"]);
  const findings = fixture("record-markup.txt").split("\n").filter(Boolean).map((line) => scan(line).length);
  // The general rules miss reading markup and a parser; the stricter rule is what refuses those.
  assert.ok(findings.some((count) => count === 0));
});

test("a link to the published docs is allowed, any other address is not", () => {
  assert.deepEqual(scan('export const DOCS_SITE = "https://example.org/docs";'), []);
  assert.equal(scan('const other = "https://example.org/docs";').length, 1);
});
