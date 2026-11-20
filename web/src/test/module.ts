// The domain module for tests, as `just wasm` built it into public/. Tests run
// in Node, which hands out its file module by name; where the module has not
// been built the tests that need it are skipped and say why.
import { http, HttpResponse } from "msw";

type Files = { existsSync(path: URL): boolean; readFileSync(path: URL): Uint8Array<ArrayBuffer>; readFileSync(path: URL, encoding: "utf8"): string };
const files = (globalThis as { process?: { getBuiltinModule?(name: string): unknown } }).process?.getBuiltinModule?.("node:fs") as Files | undefined;
// Vite would take a file address written out against this module's address for an asset of the page.
const here = import.meta.url;
const fromRoot = (path: string) => new URL(`../../../${path}`, here);
const built = fromRoot("web/public/fieldlink.wasm");

export const moduleBuilt = files?.existsSync(built) ?? false;

/** The module's bytes, or `null` when it has not been built. */
export const moduleBytes = (): Uint8Array<ArrayBuffer> | null => (moduleBuilt && files ? new Uint8Array(files.readFileSync(built)) : null);

/** Answers the page's request for the module as the service does. */
export const moduleHandler = http.get("*/fieldlink.wasm", () => {
  const bytes = moduleBytes();
  return bytes ? new HttpResponse(bytes, { headers: { "content-type": "application/wasm" } }) : new HttpResponse(null, { status: 404 });
});

/** A file of the repository as text, by its path from the repository's root; `null` when it is not there. */
export const repositoryText = (path: string): string | null => {
  const file = fromRoot(path);
  return files?.existsSync(file) ? files.readFileSync(file, "utf8") : null;
};
