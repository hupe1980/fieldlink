// The script an entry loads before its first screen, gzipped, against its budget.
// The budgets are guards against growth nobody noticed, not targets: the screens
// users feel are held by the web vitals of the throttled profile.
//
//     npm run budget             # after `npm run build`
//     node scripts/budget.mjs [dist-directory]
//
// An entry's script is its module and everything that module imports statically;
// what is imported on demand (the English words, the development line, the domain
// module's loader) arrives after the first screen and is not counted.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

/** Gzipped bytes of script an entry may load before its first screen. */
export const BUDGETS = { "offer.html": 120_000, "termin.html": 120_000, "einsatz.html": 150_000, "index.html": 250_000 };

const DESK = "src/routes/desk.tsx";
const FIRM = "src/routes/f.tsx";

/**
 * Gzipped bytes a route chunk of the main entry may add: the router's lazy
 * component of each named route file and its static imports, less what is
 * loaded before it can show, the main entry and its frame (the Desk's shell, the
 * firm's workspace). A name with two routes is the union of what each adds.
 */
export const CHUNK_BUDGETS = {
  abnahme: { budget: 60_000, routes: { "src/routes/desk/abnahme.tsx": DESK } },
  // The shared table and select (react-aria's collections, about 44 kB, the same the job list loads) put this pair above the others.
  abrechnung: { budget: 70_000, routes: { "src/routes/desk/abrechnung/index.tsx": DESK, "src/routes/desk/abrechnung/$id.tsx": DESK } },
  record: { budget: 60_000, routes: { "src/routes/desk/auftraege/$id_.akte.tsx": DESK, "src/routes/f/akte.$id.tsx": FIRM } },
  "firm-abrechnung": { budget: 60_000, routes: { "src/routes/f/abrechnung/index.tsx": FIRM, "src/routes/f/abrechnung/$id.tsx": FIRM } },
};

/** Every chunk an entry loads at once: itself and its static imports, each once. */
export function chunksOf(manifest, entry) {
  return [...keysOf(manifest, [entry])].map((key) => manifest[key].file).filter((file) => file.endsWith(".js"));
}

/** The manifest keys of some chunks and of everything they import statically, each once. */
function keysOf(manifest, entries) {
  const seen = new Set();
  const walk = (key) => {
    const chunk = manifest[key];
    if (!chunk || seen.has(key)) return;
    seen.add(key);
    for (const next of chunk.imports ?? []) walk(next);
  };
  for (const entry of entries) walk(entry);
  return seen;
}

/** The route's lazy component as the router's code splitting names it in the manifest. */
const splitKey = (route) => `${route}?tsr-split=component`;

const gzipped = (dist, files) => files.reduce((sum, file) => sum + gzipSync(readFileSync(join(dist, file)), { level: 9 }).length, 0);

/** What each named route chunk adds to the main entry, against its budget. */
export function measureChunks(dist, budgets = CHUNK_BUDGETS, entry = "index.html") {
  const manifest = JSON.parse(readFileSync(join(dist, ".vite", "manifest.json"), "utf8"));
  return Object.entries(budgets).map(([name, { budget, routes }]) => {
    const pairs = Object.entries(routes).map(([route, frame]) => [splitKey(route), splitKey(frame)]);
    if (pairs.flat().some((key) => !manifest[key])) return { entry: `chunk ${name}`, budget, bytes: null, files: 0, ok: false };
    const added = new Set();
    for (const [route, frame] of pairs) {
      const loaded = keysOf(manifest, [entry, frame]);
      for (const key of keysOf(manifest, [route])) if (!loaded.has(key)) added.add(key);
    }
    const files = [...added].map((key) => manifest[key].file).filter((file) => file.endsWith(".js"));
    const bytes = gzipped(dist, files);
    return { entry: `chunk ${name}`, budget, bytes, files: files.length, ok: bytes <= budget };
  });
}

/** One line of measure per budgeted entry of the build in `dist`. */
export function measure(dist, budgets = BUDGETS) {
  const manifestPath = join(dist, ".vite", "manifest.json");
  if (!existsSync(manifestPath)) throw new Error(`${manifestPath} does not exist: run \`npm run build\` first.`);
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  return Object.entries(budgets).map(([entry, budget]) => {
    if (!manifest[entry]) return { entry, budget, bytes: null, files: 0, ok: false };
    const files = chunksOf(manifest, entry);
    const bytes = gzipped(dist, files);
    return { entry, budget, bytes, files: files.length, ok: bytes <= budget };
  });
}

const kB = (bytes) => `${(bytes / 1000).toFixed(1)} kB`;

/** The lines to print and whether every entry and route chunk is within its budget. */
export function report(dist, budgets = BUDGETS, chunks = CHUNK_BUDGETS) {
  const rows = [...measure(dist, budgets), ...(chunks ? measureChunks(dist, chunks) : [])];
  const lines = rows.map((row) =>
    row.bytes === null
      ? `✗ ${row.entry}: not in the build's manifest`
      : row.entry.startsWith("chunk ")
        ? `${row.ok ? "✓" : "✗"} ${row.entry}: adds ${kB(row.bytes)} gzipped in ${row.files} file(s) to the main entry and its frame, budget ${kB(row.budget)}`
        : `${row.ok ? "✓" : "✗"} ${row.entry}: ${kB(row.bytes)} gzipped in ${row.files} file(s), budget ${kB(row.budget)}`,
  );
  return { lines, ok: rows.every((row) => row.ok) };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const dist = resolve(process.argv[2] ?? join(dirname(fileURLToPath(import.meta.url)), "..", "dist"));
  try {
    const { lines, ok } = report(dist);
    for (const line of lines) console.log(line);
    if (!ok) {
      console.error("\n✗ an entry loads more script before its first screen, or a route chunk adds more, than its budget allows");
      process.exit(1);
    }
  } catch (error) {
    console.error(`✗ ${error.message}`);
    process.exit(1);
  }
}
