// Einsatz's words: its own and the common ones, nothing of the Desk.
import { createI18n, type Translator } from "../i18n/core";
import { common } from "../i18n/de/common";
import { field } from "../i18n/de/field";

const de = { ...common, ...field };
export type T = Translator<typeof de>;

export const { useT } = createI18n<typeof de>(de, async () => {
  const [a, b] = await Promise.all([import("../i18n/en/common"), import("../i18n/en/field")]);
  return { ...a.common, ...b.field };
});
