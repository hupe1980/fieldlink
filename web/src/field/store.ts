// What Einsatz keeps on the phone: the last reads, drafts, photos not yet sent
// and finished visits waiting to be sent. Everything lies under the Monteur's
// namespace; another person's link on the same phone sees none of it. IndexedDB
// holds photos as blobs; where the browser has none (a test, a private window
// that refuses it) the store lives as long as the page.

const DB = "fieldlink-einsatz";
const ENTRIES = "entries";
const NAMESPACE = "fieldlink.monteur.ns";

type Backend = {
  get(key: string): Promise<unknown>;
  put(key: string, value: unknown): Promise<void>;
  del(key: string): Promise<void>;
  list(prefix: string): Promise<[string, unknown][]>;
};

function memory(): Backend {
  const entries = new Map<string, unknown>();
  return {
    get: (key) => Promise.resolve(entries.get(key)),
    put: (key, value) => Promise.resolve(void entries.set(key, value)),
    del: (key) => Promise.resolve(void entries.delete(key)),
    list: (prefix) => Promise.resolve([...entries].filter(([key]) => key.startsWith(prefix)).sort(([a], [b]) => (a < b ? -1 : 1))),
  };
}

const done = <T,>(request: IDBRequest<T>): Promise<T> =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("store"));
  });

async function indexed(): Promise<Backend> {
  const open = indexedDB.open(DB, 1);
  open.onupgradeneeded = () => open.result.createObjectStore(ENTRIES);
  const db = await done(open);
  const store = (mode: IDBTransactionMode) => db.transaction(ENTRIES, mode).objectStore(ENTRIES);
  return {
    get: (key) => done(store("readonly").get(key)),
    put: async (key, value) => void (await done(store("readwrite").put(value, key))),
    del: async (key) => void (await done(store("readwrite").delete(key))),
    list: async (prefix) => {
      const range = IDBKeyRange.bound(prefix, `${prefix}￿`);
      const tx = store("readonly");
      const [keys, values] = await Promise.all([done(tx.getAllKeys(range)), done(tx.getAll(range))]);
      return keys.map((key, index) => [String(key), values[index]]);
    },
  };
}

let backend: Backend = memory();
let persistent = false;

const local = (): Storage | null => {
  try {
    return localStorage;
  } catch {
    return null;
  }
};

let ns: string | null = local()?.getItem(NAMESPACE) ?? null;
const loaders = new Set<() => Promise<void>>();

/** Whether entries outlive the page. */
export const isPersistent = () => persistent;

/** The namespace of the Monteur this phone last knew under the current link, or `null`. */
export const namespace = () => ns;

/** A key under the current namespace; `null` without one. */
export const keyOf = (kind: "read" | "draft" | "photo" | "wait", id: string): string | null => (ns ? `${ns}:${kind}:${id}` : null);

/** Run `load` now and whenever the namespace changes: it fills a module's memory from the store. */
export function onNamespace(load: () => Promise<void>) {
  loaders.add(load);
}

/** The loaders in the order they were added, so one may rely on what an earlier one read. */
async function reload() {
  for (const load of loaders) await load().catch(() => undefined);
}

/** Open the store and read the namespace's entries; called once, before the first screen. */
export async function openStore(): Promise<void> {
  try {
    if (typeof indexedDB !== "undefined") {
      backend = await indexed();
      persistent = true;
      // Ask the browser not to clear the store when space runs short; a refusal changes nothing.
      void navigator.storage?.persist?.().catch(() => false);
    }
  } catch {
    backend = memory();
    persistent = false;
  }
  await reload();
}

/** A new link came in: until the service says whose it is, no namespace is open. */
export async function forgetNamespace() {
  ns = null;
  local()?.removeItem(NAMESPACE);
  await reload();
}

/** The service named the Monteur: his namespace opens. */
export async function identify(monteur: string) {
  if (ns === monteur) return;
  ns = monteur;
  local()?.setItem(NAMESPACE, monteur);
  await reload();
}

export const readEntry = <T,>(key: string | null): Promise<T | undefined> => (key ? (backend.get(key) as Promise<T | undefined>) : Promise.resolve(undefined));

/** Write an entry. A refusal (no space) is the caller's to state. */
export const writeEntry = (key: string | null, value: unknown): Promise<void> => (key ? backend.put(key, value) : Promise.resolve());

export const deleteEntry = (key: string | null): Promise<void> => (key ? backend.del(key) : Promise.resolve());

/** Every entry of a kind under the current namespace, by id, in key order. */
export async function entries<T>(kind: "read" | "draft" | "photo" | "wait"): Promise<[string, T][]> {
  const prefix = keyOf(kind, "");
  if (!prefix) return [];
  const found = await backend.list(prefix);
  return found.map(([key, value]) => [key.slice(prefix.length), value as T]);
}

/** For tests: an empty store in memory and no namespace. */
export async function resetStore(monteur: string | null = null) {
  backend = memory();
  persistent = false;
  ns = monteur;
  if (monteur) local()?.setItem(NAMESPACE, monteur);
  else local()?.removeItem(NAMESPACE);
  await reload();
}
