// Einsatz's service worker, written at build with the files Einsatz loads. It keeps
// Einsatz's own document and hashed files so the installed app opens without a
// signal, and nothing else: no answer under /api/, nothing of another screen.
// What Einsatz read from the service it keeps itself, per Monteur.

/** How long a navigation waits for the network before the kept document is shown. */
export const SHELL_WAIT = 3000;

/**
 * The worker's source. `files` are the paths Einsatz loads (its chunks, styles,
 * the domain module, the icons); `version` names this build's cache.
 */
export function workerSource({ version, files }) {
  return `// Einsatz's service worker, generated at build; see web/scripts/sw.mjs.
const CACHE = ${JSON.stringify(`einsatz-${version}`)};
const FILES = ${JSON.stringify([...files].sort())};
const SHELL = "/einsatz";
const WAIT = ${SHELL_WAIT};

const einsatz = (path) => path === SHELL || path.startsWith(SHELL + "/");

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      .then((cache) => cache.addAll([SHELL, ...FILES]))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((key) => key.startsWith("einsatz-") && key !== CACHE).map((key) => caches.delete(key))))
      .then(() => self.clients.claim()),
  );
});

/** The document from the network when it answers in time, else the one kept; a fresh one is kept. */
async function shell(request) {
  const cache = await caches.open(CACHE);
  const network = fetch(request).then((response) => {
    if (response.ok) cache.put(SHELL, response.clone());
    return response;
  });
  network.catch(() => undefined);
  try {
    const first = await Promise.race([network, new Promise((resolve) => setTimeout(resolve, WAIT, null))]);
    if (first) return first;
  } catch {
    // No network: the kept document.
  }
  return (await cache.match(SHELL)) ?? network;
}

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  // The service's answers carry a person's data and are never kept here.
  if (url.origin !== self.location.origin || url.pathname.startsWith("/api/")) return;
  if (request.mode === "navigate") {
    if (einsatz(url.pathname)) event.respondWith(shell(request));
    return;
  }
  if (FILES.includes(url.pathname)) {
    event.respondWith(caches.open(CACHE).then((cache) => cache.match(url.pathname)).then((kept) => kept ?? fetch(request)));
  }
});
`;
}

/** Every file a chunk loads, itself included, as paths from the root. */
export function filesOf(bundle, entry) {
  const found = new Set();
  const visit = (name) => {
    const chunk = bundle[name];
    if (!chunk || found.has(`/${name}`)) return;
    found.add(`/${name}`);
    if (chunk.type !== "chunk") return;
    for (const css of chunk.viteMetadata?.importedCss ?? []) found.add(`/${css}`);
    for (const asset of chunk.viteMetadata?.importedAssets ?? []) found.add(`/${asset}`);
    for (const next of [...chunk.imports, ...chunk.dynamicImports]) visit(next);
  };
  const start = Object.values(bundle).find((chunk) => chunk.type === "chunk" && chunk.isEntry && chunk.facadeModuleId?.endsWith(entry));
  if (start) visit(start.fileName);
  return [...found];
}
