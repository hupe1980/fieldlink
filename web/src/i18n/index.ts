// The main entry's messages: every dictionary. The light entries build their
// own translator over fewer (see core.ts).
import { createI18n, type Keys, type Translator } from "./core";
import { de } from "./de";

export { restoreLanguage, setLanguage, useLanguage, type Language, type Params } from "./core";
export type Messages = typeof de;
export type MessageKey = Keys<Messages>;
export type T = Translator<Messages>;

export const { translate, useT } = createI18n<Messages>(de, async () => (await import("./en")).en);
