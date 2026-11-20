/// <reference types="vitest/config" />
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";
import tailwindcss from "@tailwindcss/vite";
import { tanstackRouter } from "@tanstack/router-plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Connect, type Plugin } from "vite";

/** Where the service answers while the screens run from Vite. */
const SERVICE = process.env.FIELDLINK_API ?? "http://127.0.0.1:8080";
const proxy = Object.fromEntries(["/api", "/openapi.json", "/health"].map((path) => [path, { target: SERVICE, changeOrigin: true }]));

/**
 * The policy the service sends with the document; `vite preview` sends the same, so the end-to-end run sees a violation.
 * `'wasm-unsafe-eval'` permits compiling the domain module and nothing else; `blob:` shows a photo fetched with a credential.
 */
export const CSP = [
  "default-src 'none'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self'",
  "img-src 'self' data: blob:",
  "connect-src 'self'",
  "frame-src 'self'",
  "base-uri 'none'",
  "form-action 'self'",
  "frame-ancestors 'self'",
].join("; ");

/** The camera for this origin only; no page asks where the device is. */
export const PERMISSIONS = "camera=(self), geolocation=(), microphone=()";

/** The document that answers a path, as the service picks it. */
export const documentFor = (path: string): string =>
  /^\/a\/[^/]+\/?$/.test(path) ? "/offer.html" : /^\/einsatz(\/|$)/.test(path) ? "/einsatz.html" : "/index.html";

const MODULE = "fieldlink.wasm";
/** The domain module as `just wasm` builds it. */
const modulePath = () => resolve(import.meta.dirname, "public", MODULE);

/** Vite serves three documents by path as the service does, and the mock build carries the domain module. */
function entries(mock: boolean): Plugin {
  const pick: Connect.NextHandleFunction = (request, response, next) => {
    const [path = "/", query] = (request.url ?? "/").split("?");
    if (mock && path === `/${MODULE}` && existsSync(modulePath())) {
      response.setHeader("content-type", "application/wasm");
      return response.end(readFileSync(modulePath()));
    }
    const wantsDocument = request.method === "GET" && !path.includes(".") && !path.startsWith("/api") && !path.startsWith("/@") && !path.startsWith("/src/");
    if (wantsDocument && documentFor(path) !== "/index.html") request.url = `${documentFor(path)}${query ? `?${query}` : ""}`;
    next();
  };
  return {
    name: "fieldlink-entries",
    configureServer: (server) => void server.middlewares.use(pick),
    configurePreviewServer: (server) => void server.middlewares.use(pick),
    generateBundle() {
      // The mock build has its own public directory; the module is not in it.
      if (mock && existsSync(modulePath())) this.emitFile({ type: "asset", fileName: MODULE, source: readFileSync(modulePath()) });
    },
  };
}

/** react-aria carries its strings in 34 languages; the screens speak German and English. */
const KEPT_LOCALES = new Set(["de-DE", "en-US"]);
const ARIA_LOCALE = /[\\/]node_modules[\\/]react-(?:aria|aria-components|stately)[\\/]dist[\\/].*[\\/]intl[\\/](?:.*[\\/])?([a-z]{2}-[A-Z]{2})\.mjs$/;

/** Every other language becomes an empty entry, which react-aria's dictionary skips. */
function ariaLocales(): Plugin {
  return {
    name: "fieldlink-aria-locales",
    enforce: "pre",
    load(id) {
      const locale = ARIA_LOCALE.exec(id)?.[1];
      return locale && !KEPT_LOCALES.has(locale) ? "export default undefined;" : null;
    },
  };
}

/** What the service sends compressed; a smaller file is not worth a second request's header. */
const COMPRESSIBLE = /\.(?:js|css|html|svg|json|wasm|txt)$/;
const SMALLEST = 1024;

/** Brotli and gzip next to every file worth it, which the service picks by `Accept-Encoding`: compressed once at build, never per request. */
function precompress(): Plugin {
  let outDir = "";
  return {
    name: "fieldlink-precompress",
    apply: "build",
    configResolved: (config) => void (outDir = resolve(config.root, config.build.outDir)),
    closeBundle() {
      const walk = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap((entry) => (entry.isDirectory() ? (entry.name.startsWith(".") ? [] : walk(join(dir, entry.name))) : [join(dir, entry.name)]));
      for (const file of walk(outDir)) {
        if (!COMPRESSIBLE.test(file) || statSync(file).size < SMALLEST) continue;
        const source = readFileSync(file);
        writeFileSync(`${file}.br`, brotliCompressSync(source, { params: { [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY, [constants.BROTLI_PARAM_SIZE_HINT]: source.length } }));
        writeFileSync(`${file}.gz`, gzipSync(source, { level: constants.Z_BEST_COMPRESSION }));
      }
    },
  };
}

export default defineConfig(({ mode }) => ({
  plugins: [tanstackRouter({ target: "react", autoCodeSplitting: true }), react(), tailwindcss(), entries(mode === "mock"), ariaLocales(), ...(mode === "mock" ? [] : [precompress()])],
  // The mock build carries the mock's service worker; the real one never does.
  publicDir: mode === "mock" ? "mock-public" : "public",
  build: {
    target: "es2022",
    manifest: true,
    // Every browser the screens run in preloads modules itself.
    modulePreload: { polyfill: false },
    sourcemap: false,
    outDir: mode === "mock" ? "dist-mock" : "dist",
    rolldownOptions: {
      input: ["index.html", "offer.html", "einsatz.html"],
      // What every entry loads goes out as one file: React, and the few modules the light entries share.
      // Many small files would each cost a request and compress worse than one.
      output: { codeSplitting: { groups: [{ name: "base", test: /node_modules\/(react|react-dom|scheduler)\/|src\/(lite\/(Button|DevSlot)|i18n\/(core|format|de\/common)|api\/(lite|problem|development)|ui\/(shapes|announce))\./ }] } },
    },
  },
  server: { port: 5173, proxy },
  preview: {
    port: 4173,
    proxy,
    headers: {
      "Content-Security-Policy": CSP,
      "Permissions-Policy": PERMISSIONS,
      "Referrer-Policy": "no-referrer",
      "X-Content-Type-Options": "nosniff",
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    css: false,
  },
}));
