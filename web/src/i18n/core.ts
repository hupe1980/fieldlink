// Messages and language for any set of dictionaries. German is the source;
// English is loaded when chosen. Every entry builds its translator over the
// dictionaries it shows, so a light entry never carries the Desk's words.
import { useSyncExternalStore } from "react";
import { formatNumber } from "./format";

export type Language = "de" | "en";
type Plural = { one: string; other: string };
type Leaf = string | Plural;
export type Keys<M, P extends string = ""> = {
  [K in keyof M & string]: M[K] extends Leaf ? `${P}${K}` : Keys<M[K], `${P}${K}.`>;
}[keyof M & string];
export type Params = Record<string, string | number>;
export type Translator<M> = (key: Keys<M>, params?: Params) => string;

const KEY = "fieldlink.language";
let language: Language = "de";
const listeners = new Set<() => void>();
/** One per set of dictionaries: fetches its English part. */
const loaders = new Set<() => Promise<void>>();

const notify = () => {
  for (const listener of listeners) listener();
};

const lookup = (catalogue: object, key: string): Leaf | undefined => {
  let node: unknown = catalogue;
  for (const part of key.split(".")) {
    if (node && typeof node === "object" && part in node) node = (node as Record<string, unknown>)[part];
    else return undefined;
  }
  return node as Leaf;
};

/** Fill a message's `{placeholders}`; a number is written the German way. */
const fill = (entry: Leaf, params?: Params): string => {
  const text = typeof entry === "string" ? entry : params?.count === 1 ? entry.one : entry.other;
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const value = params[name];
    if (value === undefined) return whole;
    return typeof value === "number" ? formatNumber(value) : value;
  });
};

/** A translator over one set of dictionaries. Until its English part has arrived it speaks German. */
export function createI18n<M extends object>(de: M, loadEn: () => Promise<M>) {
  let en: M | undefined;
  const load = async () => {
    en ??= await loadEn();
  };
  loaders.add(load);
  if (language === "en") void load().then(notify);

  const translate = (lang: Language, key: Keys<M>, params?: Params): string =>
    fill((lang === "en" && en ? lookup(en, key) : undefined) ?? lookup(de, key) ?? key, params);
  const translators: Record<Language, Translator<M>> = {
    de: (key, params) => translate("de", key, params),
    en: (key, params) => translate("en", key, params),
  };
  return { translate, useT: (): Translator<M> => translators[useLanguage()] };
}

export async function setLanguage(next: Language) {
  if (next === "en") await Promise.all([...loaders].map((load) => load()));
  language = next;
  try {
    localStorage.setItem(KEY, next);
  } catch {
    /* the choice lives as long as the page */
  }
  document.documentElement.lang = next;
  notify();
}

/** Restore the chosen language before the first paint. */
export async function restoreLanguage() {
  try {
    if (localStorage.getItem(KEY) === "en") await setLanguage("en");
  } catch {
    /* German */
  }
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export const useLanguage = (): Language => useSyncExternalStore(subscribe, () => language, () => language);
