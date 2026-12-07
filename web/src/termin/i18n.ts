// The household page's words: one German dictionary per `anrede`, one English one.
import { createI18n, type Translator } from "../i18n/core";
import { common } from "../i18n/de/common";
import { terminDu, terminSie } from "../i18n/de/termin";

const sie = { ...common, ...terminSie };
type Words = typeof sie;
const loadEn = async (): Promise<Words> => {
  const [a, b] = await Promise.all([import("../i18n/en/common"), import("../i18n/en/termin")]);
  return { ...a.common, ...b.terminSie };
};

const bySie = createI18n<Words>(sie, loadEn);
const byDu = createI18n<Words>({ ...common, ...terminDu }, loadEn);

export type Anrede = "sie" | "du";
export type T = Translator<Words>;

/** The translator for how the Auftraggeber addresses its households. */
export function useT(anrede: Anrede = "sie"): T {
  const sieT = bySie.useT();
  const duT = byDu.useT();
  return anrede === "du" ? duT : sieT;
}
