// Decides the sample questions and measures two pictures twice, natively and in the
// WebAssembly module, and fails unless the answers are the same bytes.
//
// Run `just wasm` first; `just parity` does both.

import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const catalogue = "catalog/example-msb";
const read = (file) => readFileSync(join(root, catalogue, file), "utf8");

const module = new WebAssembly.Module(
  readFileSync(join(root, "site/static/playground/fieldlink.wasm")),
);
const imports = WebAssembly.Module.imports(module);
if (imports.length > 0) {
  console.error(`❌ the module imports ${imports.map((i) => `${i.module}.${i.name}`).join(", ")}`);
  process.exit(1);
}
const { memory, fl_alloc, fl_free, fl_call, fl_measure, fl_verify } = new WebAssembly.Instance(module).exports;

/** The bytes of a packed response, released after reading. */
function unpack(packed) {
  const out = Number(packed >> 32n);
  const len = Number(packed & 0xffffffffn);
  const bytes = Buffer.from(new Uint8Array(memory.buffer, out, len));
  fl_free(out, len);
  return bytes;
}

/** One request through the C ABI; returns the response's bytes. */
function call(request) {
  const input = new TextEncoder().encode(JSON.stringify(request));
  const ptr = fl_alloc(input.length);
  new Uint8Array(memory.buffer, ptr, input.length).set(input);
  const packed = fl_call(ptr, input.length);
  fl_free(ptr, input.length);
  return unpack(packed);
}

/** Grey RGBA pixels of a luminance picture through the pixel export. */
function measurePixels(luma, width, height) {
  const ptr = fl_alloc(luma.length * 4);
  const rgba = new Uint8Array(memory.buffer, ptr, luma.length * 4);
  for (let i = 0; i < luma.length; i += 1) {
    rgba.set([luma[i], luma[i], luma[i], 255], i * 4);
  }
  const packed = fl_measure(ptr, luma.length * 4, width, height);
  fl_free(ptr, luma.length * 4);
  return unpack(packed);
}

/** The native measure of a request, through the repository's task runner. */
function nativeMeasure(request, dir, name) {
  const file = join(dir, `${name}.json`);
  writeFileSync(file, JSON.stringify(request));
  const run = spawnSync("cargo", ["run", "-q", "-p", "xtask", "--", "measure", file], {
    cwd: root,
    stdio: ["ignore", "pipe", "inherit"],
  });
  if (run.status !== 0) {
    console.error(`❌ xtask measure ${name}: exit status ${run.status}`);
    process.exit(1);
  }
  return run.stdout.subarray(0, run.stdout.length - 1);
}

/** The command line's standard output without its trailing newline. */
function native(args) {
  const run = spawnSync("cargo", ["run", "-q", "-p", "fieldlink-cli", "--", ...args], {
    cwd: root,
    stdio: ["ignore", "pipe", "inherit"],
  });
  // The exit status is the verdict: 0 for yes, 1 for no. Anything else is no answer.
  if (run.status !== 0 && run.status !== 1) {
    console.error(`❌ fieldlink ${args.join(" ")}: exit status ${run.status}`);
    process.exit(1);
  }
  return run.stdout.subarray(0, run.stdout.length - 1);
}

const files = [
  "catalog.toml",
  "jobs/zaehlerwechsel.toml",
  "tests/eligibility.toml",
  "tests/completeness.toml",
].map((path) => ({ path, text: read(path) }));
const job = "zaehlerwechsel";
const parties = JSON.parse(read("parties.json"));
const facts = JSON.parse(read("facts.json"));
const evidence = JSON.parse(read("evidence.json"));
const evidenceOpen = JSON.parse(read("evidence-open.json"));

const eligible = (on, person) => ({
  name: `eligible on ${on}${person ? " with the person" : ""}`,
  wasm: { op: "eligible", files, job, parties, on, person },
  cli: [
    "eligible", catalogue, "--job", job, "--parties", `${catalogue}/parties.json`,
    "--on", on, "--json", ...(person ? ["--person"] : []),
  ],
});
const cases = [
  eligible("2027-01-12", true),
  eligible("2028-01-12", true),
  eligible("2028-01-12", false),
  {
    name: "complete for the sample visit",
    wasm: { op: "complete", files, job, facts, evidence },
    cli: [
      "complete", catalogue, "--job", job, "--facts", `${catalogue}/facts.json`,
      "--evidence", `${catalogue}/evidence.json`, "--json",
    ],
  },
  {
    name: "complete for the visit with unmet items",
    wasm: { op: "complete", files, job, facts, evidence: evidenceOpen },
    cli: [
      "complete", catalogue, "--job", job, "--facts", `${catalogue}/facts.json`,
      "--evidence", `${catalogue}/evidence-open.json`, "--json",
    ],
  },
];

let failed = false;
for (const { name, wasm, cli } of cases) {
  const [a, b] = [native(cli), call(wasm)];
  if (a.length === 0 || !a.equals(b)) {
    failed = true;
    console.error(`❌ ${name}\n  native: ${a}\n  wasm:   ${b}`);
  }
}
// Two luminance pictures: fine stripes with noise, which measure high, and a soft
// gradient larger than the working size, which measures low.
const pictures = [
  {
    name: "a striped picture",
    width: 640,
    height: 480,
    at: (x, y) => ((x >> 3) % 2 === 0 ? 210 : 40) + ((x * 31 + y * 17) % 23),
  },
  {
    name: "a soft picture",
    width: 1600,
    height: 1200,
    at: (x, y) => 20 + Math.floor((x + y) / 14),
  },
];
const scratch = mkdtempSync(join(tmpdir(), "fieldlink-parity-"));
for (const { name, width, height, at } of pictures) {
  const luma = new Uint8Array(width * height);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      luma[y * width + x] = at(x, y);
    }
  }
  const request = { op: "measure", width, height, luma: Buffer.from(luma).toString("base64") };
  const a = nativeMeasure(request, scratch, name.replaceAll(" ", "-"));
  const [b, c] = [call(request), measurePixels(luma, width, height)];
  if (a.length === 0 || !a.equals(b) || !a.equals(c) || !a.toString().startsWith('{"sharpness":')) {
    failed = true;
    console.error(`❌ ${name}\n  native: ${a}\n  wasm:   ${b}\n  pixels: ${c}`);
  }
}
// Twenty bundles, valid and invalid: the verdict natively, through `fl_call` and
// through `fl_verify` must be the same bytes.
const bundles = mkdtempSync(join(tmpdir(), "fieldlink-parity-bundles-"));
const made = spawnSync("cargo", ["run", "-q", "-p", "xtask", "--", "sample-akte", "--parity", bundles], {
  cwd: root,
  stdio: ["ignore", "ignore", "inherit"],
});
if (made.status !== 0) {
  console.error("❌ the parity bundles could not be written");
  process.exit(1);
}
let verdicts = 0;
for (const name of readdirSync(bundles).filter((file) => file.endsWith(".zip")).sort()) {
  const stem = join(bundles, name.slice(0, -4));
  const bytes = readFileSync(`${stem}.zip`);
  const keys = readFileSync(`${stem}.keys`, "utf8");
  const nativeVerdict = readFileSync(`${stem}.json`);
  const viaCall = call({ op: "verify", bundle: bytes.toString("base64"), keys: keys || null });
  const keyBytes = new TextEncoder().encode(keys);
  const bundlePtr = fl_alloc(bytes.length);
  new Uint8Array(memory.buffer, bundlePtr, bytes.length).set(bytes);
  const keysPtr = fl_alloc(keyBytes.length);
  new Uint8Array(memory.buffer, keysPtr, keyBytes.length).set(keyBytes);
  const viaExport = unpack(fl_verify(bundlePtr, bytes.length, keysPtr, keyBytes.length));
  fl_free(bundlePtr, bytes.length);
  fl_free(keysPtr, keyBytes.length);
  if (!nativeVerdict.equals(viaCall) || !nativeVerdict.equals(viaExport)) {
    failed = true;
    console.error(`❌ ${name}\n  native: ${nativeVerdict}\n  call:   ${viaCall}\n  export: ${viaExport}`);
  }
  verdicts += 1;
}
rmSync(bundles, { recursive: true, force: true });
if (verdicts !== 22) {
  failed = true;
  console.error(`❌ ${verdicts} parity bundles instead of 22`);
}
rmSync(scratch, { recursive: true, force: true });

if (failed) {
  process.exit(1);
}
console.log(
  `⚖️ parity: ${cases.length + pictures.length + verdicts} answers are the same bytes natively and in WebAssembly`,
);
