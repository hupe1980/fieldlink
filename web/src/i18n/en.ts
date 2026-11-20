// The complete English translation of de.ts. Sentences the service writes stay German.
import { common } from "./en/common";
import { desk } from "./en/desk";
import { dev } from "./en/dev";
import { einsatz } from "./en/einsatz";
import { firm } from "./en/firm";
import { money } from "./en/money";
import { offer } from "./en/offer";
import type { Messages } from "./index";

export const en: Messages = { ...common, ...desk, ...firm, ...money, ...offer, ...einsatz, ...dev };
