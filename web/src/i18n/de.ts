// Every word the screens write. German is the source; en.ts translates it.
// Staff are addressed with „du", a firm with „ihr".
import { common } from "./de/common";
import { desk } from "./de/desk";
import { dev } from "./de/dev";
import { einsatz } from "./de/einsatz";
import { firm } from "./de/firm";
import { money } from "./de/money";
import { offer } from "./de/offer";

export const de = { ...common, ...desk, ...firm, ...money, ...offer, ...einsatz, ...dev };
