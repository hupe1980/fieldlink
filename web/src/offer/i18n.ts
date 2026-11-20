// The offer page's words: its own and the common ones, nothing of the Desk.
import { createI18n } from "../i18n/core";
import { common } from "../i18n/de/common";
import { offer } from "../i18n/de/offer";

const de = { ...common, ...offer };

export const { useT } = createI18n<typeof de>(de, async () => {
  const [a, b] = await Promise.all([import("../i18n/en/common"), import("../i18n/en/offer")]);
  return { ...a.common, ...b.offer };
});
