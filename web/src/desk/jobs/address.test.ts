import { describe, expect, it } from "vitest";
import { type T, translate } from "../../i18n";
import { placeOf } from "./address";

const t: T = (key, params) => translate("de", key, params);

describe("placeOf", () => {
  it("names the address, the site's label, or the erasure", () => {
    expect(placeOf({ street: "Hauptstraße", house_number: "12", addition: "a", postcode: "48143", town: "Musterstadt" }, t)).toBe(
      "Hauptstraße 12 a, 48143 Musterstadt",
    );
    expect(placeOf({ location_label: "Trafostation Nord", street: null }, t)).toBe("Trafostation Nord");
    expect(placeOf({ street: null, erased_at: "2026-11-19T07:00:00Z" }, t)).toBe("Daten gelöscht am 19.11.2026");
    expect(placeOf({ street: null }, t)).toBe("—");
  });
});
