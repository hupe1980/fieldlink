import assert from "node:assert/strict";
import { test } from "node:test";
import vm from "node:vm";
import { filesOf, workerSource } from "./sw.mjs";

const ORIGIN = "https://fieldlink.test";
const FILES = ["/assets/einsatz-abc.js", "/assets/base-def.js", "/assets/einsatz-ghi.css", "/fieldlink.wasm"];

/** The worker in a sandbox: which requests it answers, and what lands in its cache. */
function worker({ online = true } = {}) {
  const listeners = {};
  const stores = new Map();
  const fetched = [];
  const cacheOf = (name) => {
    if (!stores.has(name)) stores.set(name, new Map());
    const entries = stores.get(name);
    return {
      addAll: async (paths) => paths.forEach((path) => entries.set(path, `kept ${path}`)),
      put: async (key, value) => void entries.set(typeof key === "string" ? key : new URL(key.url).pathname, value),
      match: async (key) => entries.get(key),
    };
  };
  const context = {
    self: { location: { origin: ORIGIN }, addEventListener: (type, listener) => (listeners[type] = listener), skipWaiting: async () => {}, clients: { claim: async () => {} } },
    caches: { open: async (name) => cacheOf(name), keys: async () => [...stores.keys()], delete: async (name) => stores.delete(name) },
    fetch: async (request) => {
      fetched.push(request.url);
      if (!online) throw new TypeError("offline");
      return { ok: true, clone: () => `fresh ${request.url}` };
    },
    URL,
    setTimeout,
    Promise,
  };
  vm.runInNewContext(workerSource({ version: "v1", files: FILES }), context);
  const answer = async (path, mode = "cors", method = "GET") => {
    let response;
    listeners.fetch({ request: { url: `${ORIGIN}${path}`, mode, method }, respondWith: (promise) => (response = promise) });
    return response === undefined ? undefined : await response;
  };
  const install = async () => {
    let done;
    listeners.install({ waitUntil: (promise) => (done = promise) });
    await done;
  };
  return { answer, install, stores, fetched };
}

test("the worker keeps Einsatz's document and files and answers nothing under /api/", async () => {
  const sw = worker();
  await sw.install();
  const kept = [...sw.stores.get("einsatz-v1").keys()].sort();
  assert.deepEqual(kept, ["/einsatz", ...FILES].sort());
  for (const path of ["/api/v1/field", "/api/v1/field/jobs?day=2026-11-19", "/api/v1/field/visits/1/photos/old-photo"]) {
    assert.equal(await sw.answer(path), undefined, path);
    assert.equal(await sw.answer(path, "navigate"), undefined, path);
  }
  assert.equal(await sw.answer("/api/v1/field/visits/1/submit", "cors", "POST"), undefined);
  // Another screen of the service is none of its business.
  assert.equal(await sw.answer("/einsatzplan", "navigate"), undefined);
  assert.equal(await sw.answer("/f/auftraege", "navigate"), undefined);
  assert.equal(await sw.answer("/assets/desk-xyz.js"), undefined);
  assert.equal(await sw.answer("/assets/einsatz-abc.js"), "kept /assets/einsatz-abc.js");
});

test("a navigation goes to the network first and keeps what came; without one the kept document opens", async () => {
  const online = worker();
  await online.install();
  const fresh = await online.answer("/einsatz/auftrag/1", "navigate");
  assert.equal(fresh.ok, true);
  assert.deepEqual(online.fetched, [`${ORIGIN}/einsatz/auftrag/1`]);
  assert.equal(online.stores.get("einsatz-v1").get("/einsatz"), `fresh ${ORIGIN}/einsatz/auftrag/1`);

  const cellar = worker({ online: false });
  cellar.stores.set("einsatz-v1", new Map([["/einsatz", "kept /einsatz"]]));
  assert.equal(await cellar.answer("/einsatz/auftrag/1", "navigate"), "kept /einsatz");
});

test("Einsatz's files are its entry's chunks, their styles and what they load on demand", () => {
  const chunk = (fileName, extra) => ({ type: "chunk", fileName, imports: [], dynamicImports: [], isEntry: false, viteMetadata: { importedCss: new Set(), importedAssets: new Set() }, ...extra });
  const bundle = {
    "assets/einsatz-1.js": chunk("assets/einsatz-1.js", { isEntry: true, facadeModuleId: "/w/einsatz.html", imports: ["assets/base-2.js"], dynamicImports: ["assets/en-3.js"], viteMetadata: { importedCss: new Set(["assets/einsatz-4.css"]), importedAssets: new Set() } }),
    "assets/base-2.js": chunk("assets/base-2.js"),
    "assets/en-3.js": chunk("assets/en-3.js"),
    "assets/desk-5.js": chunk("assets/desk-5.js", { isEntry: true, facadeModuleId: "/w/index.html" }),
  };
  assert.deepEqual(filesOf(bundle, "einsatz.html").sort(), ["/assets/base-2.js", "/assets/einsatz-1.js", "/assets/einsatz-4.css", "/assets/en-3.js"]);
});
