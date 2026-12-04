// Guards over the screens' source. Each rule is first seen to fail on a
// fixture, then run over src/: a rule that cannot fire protects nothing.
//
//     npm run guards
//
// The screens never turn a string into markup or code, they speak to no origin
// but their own, and they never ask where the device is:
// - no `dangerouslySetInnerHTML`, `innerHTML`, `outerHTML` or `insertAdjacentHTML`
// - no `eval(…)`, no `new Function(…)`
// - no event handler written as a string (`onclick="…"`, `setAttribute("on…")`)
// - no absolute http(s) address, except in comments and in the constants that
//   name the problem types and the event schemas (identifiers, never fetched)
// - no `navigator.geolocation`
//
// The screens that show what other parties wrote beside money and evidence (the
// Akte, the statements) hold to more: no `innerHTML` at all, no `srcdoc`, no
// `DOMParser`, no `createContextualFragment`, no `document.write`, no frame.
//
// The policy sent with every document allows script from this origin and the
// compiling of WebAssembly, and nothing else: `script-src 'self' 'wasm-unsafe-eval'`.
//
// The light entries (the offer page, Einsatz) import neither the router nor the
// component library, however far down their imports go.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..");
const fixtures = join(here, "fixtures", "guards");

const RULES = [
  { name: "markup from a string", pattern: /dangerouslySetInnerHTML|\.(innerHTML|outerHTML)\s*=|insertAdjacentHTML/ },
  { name: "eval", pattern: /\beval\s*\(/ },
  { name: "new Function", pattern: /\bnew\s+Function\b/ },
  { name: "event handler as a string", pattern: /\bon[a-z]+\s*=\s*(["'`]|\{\s*["'`])|setAttribute\(\s*["'`]on/ },
  // DOCS_SITE is the published docs' verifier: a link a person follows, never fetched.
  { name: "address of another origin", pattern: /https?:\/\//, allow: /\b(PROBLEM_TYPE|EVENT_SCHEMA|RESULT_SCHEMA|DOCS_SITE)\s*=/ },
  { name: "the device's location", pattern: /\bgeolocation\b/ },
];

/** The directories whose screens show the Akte and the statements, and what they never use. */
export const STRICT_DIRS = ["src/ui/record", "src/ui/statement", "src/desk/abrechnung", "src/firm/abrechnung"];
const STRICT_RULES = [{ name: "markup in an Akte or statement screen", pattern: /innerHTML|outerHTML|dangerouslySetInnerHTML|srcDoc|srcdoc|DOMParser|createContextualFragment|document\.write|<iframe/ }];

/** Drop comments, keeping line numbers; `//` after a colon is part of an address, not a comment. */
const withoutComments = (source) =>
  source.replace(/\/\*[\s\S]*?\*\//g, (block) => block.replace(/[^\n]/g, " ")).replace(/(^|[^:"'`\\])\/\/.*$/gm, "$1");

/** Every finding in one file's text as `{ rule, line, text }`. */
export function scan(source, rules = RULES) {
  const findings = [];
  withoutComments(source)
    .split("\n")
    .forEach((text, index) => {
      for (const rule of rules) {
        if (rule.pattern.test(text) && !rule.allow?.test(text)) findings.push({ rule: rule.name, line: index + 1, text: text.trim().slice(0, 120) });
      }
    });
  return findings;
}

/** What `script-src` must be, token for token. */
export const SCRIPT_SRC = ["'self'", "'wasm-unsafe-eval'"];

/** What is wrong with the policy written in a configuration's text; empty when it is as it must be. */
export function policyFindings(source) {
  const directive = /["'`]script-src\s+([^"`]*)["'`]/.exec(withoutComments(source));
  if (!directive) return ["no script-src directive"];
  const tokens = directive[1].trim().split(/\s+/);
  const findings = [];
  for (const token of tokens) if (!SCRIPT_SRC.includes(token)) findings.push(`script-src allows ${token}`);
  for (const token of SCRIPT_SRC) if (!tokens.includes(token)) findings.push(`script-src lacks ${token}`);
  return findings;
}

/** Packages a light entry must not load. */
const HEAVY = /^(@tanstack\/|react-aria|@react-aria\/|@react-stately\/|@internationalized\/)/;
const IMPORT = /(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)(["'])([^"']+)\1/g;

const resolveModule = (from, specifier) => {
  const base = resolve(dirname(from), specifier);
  for (const candidate of [base, `${base}.ts`, `${base}.tsx`, join(base, "index.ts"), join(base, "index.tsx")]) {
    if (existsSync(candidate) && statSync(candidate).isFile()) return candidate;
  }
  return null;
};

/** Every heavy package reachable from `entry` through static and dynamic imports, as `{ file, specifier }`. */
export function heavyImports(entry) {
  const seen = new Set();
  const findings = [];
  const walk = (file) => {
    if (seen.has(file)) return;
    seen.add(file);
    if (!/\.(ts|tsx|mjs|js)$/.test(file)) return;
    for (const [, , specifier] of withoutComments(readFileSync(file, "utf8")).matchAll(IMPORT)) {
      if (specifier.startsWith(".")) {
        const next = resolveModule(file, specifier);
        if (next) walk(next);
      } else if (HEAVY.test(specifier)) findings.push({ file, specifier });
    }
  };
  walk(entry);
  return findings;
}

const files = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return files(path);
    return /\.(ts|tsx|css|html)$/.test(entry.name) ? [path] : [];
  });

const fixture = (name) => readFileSync(join(fixtures, name), "utf8");

/** Each rule fires on its fixture and stays silent on what is allowed; the number of fixtures that did not behave. */
export function selfTest(log = console.log) {
  const MUST_FAIL = {
    "markup from a string": ['<div dangerouslySetInnerHTML={{ __html: text }} />', "node.innerHTML = text;"],
    eval: ['eval("1 + 1");'],
    "new Function": ['const f = new Function("return 1");'],
    "event handler as a string": ['<button onclick="go()">', 'node.setAttribute("onclick", code);'],
    "address of another origin": ['fetch("https://example.org/api");', 'const base = `http://127.0.0.1:8080`;'],
    "the device's location": [fixture("geolocation.txt")],
  };
  const MUST_PASS = [
    "// see https://example.org/docs",
    "/* https://example.org */ const a = 1;",
    'export const PROBLEM_TYPE = "https://fieldlink.dev/problems/";',
    "<Button onPress={() => go()} />",
    "const evaluate = (value) => value;",
    "// never navigator.geolocation",
  ];
  let broken = 0;
  const expect = (fired, what, detail) => {
    if (!fired) broken += 1;
    log(`${fired ? "✓" : "✗"} ${what} — ${fired ? "refused, as it must be" : `PASSED a broken claim: ${detail}`}`);
  };
  for (const [rule, cases] of Object.entries(MUST_FAIL)) {
    for (const text of cases) expect(scan(text).some((finding) => finding.rule === rule), rule, text.trim());
  }
  for (const text of MUST_PASS) {
    if (scan(text).length > 0) {
      broken += 1;
      log(`✗ refused what is allowed: ${text}`);
    }
  }
  for (const name of ["policy-unsafe-inline.txt", "policy-unsafe-eval.txt", "policy-missing.txt"]) {
    expect(policyFindings(fixture(name)).length > 0, "script policy", name);
  }
  if (policyFindings(fixture("policy-good.txt")).length > 0) {
    broken += 1;
    log("✗ refused the policy as it must be");
  }
  for (const text of fixture("record-markup.txt").split("\n").filter(Boolean)) {
    expect(scan(text, STRICT_RULES).length > 0, "markup in an Akte or statement screen", text.trim());
  }
  if (scan("<p>{objection.note}</p>", STRICT_RULES).length > 0) {
    broken += 1;
    log("✗ refused a note shown as text");
  }
  const heavy = heavyImports(join(fixtures, "light-entry", "main.tsx")).map((finding) => finding.specifier);
  expect(heavy.includes("react-aria-components"), "light entry", "the component library behind a static import");
  expect(heavy.includes("@tanstack/react-router"), "light entry", "the router behind an import on demand");
  if (heavyImports(join(fixtures, "light-entry", "clean.tsx")).length > 0) {
    broken += 1;
    log("✗ refused a light entry that imports only React");
  }
  return broken;
}

/** The entries that load neither the router nor the component library. */
export const LIGHT_ENTRIES = ["src/offer/main.tsx", "src/field/main.tsx"];

/** Every finding in the screens' source, as printable lines. */
export function check() {
  const lines = [];
  for (const path of [...files(join(root, "src")), ...["index.html", "offer.html", "einsatz.html"].map((name) => join(root, name))]) {
    // A test states addresses as data (a subscription's, a refused one); nothing of a test is fetched or shipped.
    const inTest = /\.test\.tsx?$/.test(path);
    for (const finding of scan(readFileSync(path, "utf8"))) {
      if (inTest && finding.rule === "address of another origin") continue;
      lines.push(`${relative(root, path)}:${finding.line} ${finding.rule}: ${finding.text}`);
    }
  }
  for (const dir of STRICT_DIRS) {
    if (!existsSync(join(root, dir))) {
      lines.push(`${dir}: the directory does not exist`);
      continue;
    }
    for (const path of files(join(root, dir))) {
      for (const finding of scan(readFileSync(path, "utf8"), STRICT_RULES)) lines.push(`${relative(root, path)}:${finding.line} ${finding.rule}: ${finding.text}`);
    }
  }
  for (const finding of policyFindings(readFileSync(join(root, "vite.config.ts"), "utf8"))) lines.push(`vite.config.ts: ${finding}`);
  for (const entry of LIGHT_ENTRIES) {
    if (!existsSync(join(root, entry))) lines.push(`${entry}: the light entry does not exist`);
    else for (const finding of heavyImports(join(root, entry))) lines.push(`${relative(root, finding.file)}: a light entry (${entry}) imports ${finding.specifier}`);
  }
  return lines;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const broken = selfTest();
  if (broken > 0) {
    console.error(`\n✗ ${broken} guard fixture(s) did not behave`);
    process.exit(1);
  }
  const findings = check();
  for (const finding of findings) console.error(`✗ ${finding}`);
  if (findings.length > 0) {
    console.error(`\n✗ ${findings.length} finding(s) in the screens' source`);
    process.exit(1);
  }
  console.log("\n✓ the screens' source turns no string into markup or code, names no other origin, asks for no location,");
  console.log("  the script policy is 'self' 'wasm-unsafe-eval', and the light entries load neither router nor component library");
}
