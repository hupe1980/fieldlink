import { beforeEach, describe, expect, it } from "vitest";
import { CATALOG_FILES } from "../mocks/catalog";
import { moduleBuilt } from "../test/module";
import { complete, measure, setDomainModule } from "./domain";

const FACTS = { device: { serial: "1ESY1160123456" }, registers: [{ code: "1.8.1", unit: "kWh" }, { code: "1.8.2", unit: "kWh" }], facts: [] };
const photo = (sharp: boolean, kept: string | null = null) => ({ photo: { digest: "sha256:aa", findings: { sharp }, kept } });
const EVIDENCE = {
  "old-serial": { scan: "1ESY1160123456" },
  "old-reading": { reading: { "1.8.1": "45210.5", "1.8.2": "1200" } },
  "old-photo": photo(true),
  "new-serial": { scan: "1ESY1160777001" },
  "new-reading": { reading: { "1.8.1": "0", "1.8.2": "0" } },
  "new-photo": photo(true),
  marks: { choice: "intact" },
};
const decide = (captures: Record<string, unknown>) => complete(CATALOG_FILES, "zaehlerwechsel", FACTS, { captures });

/** A checkerboard of `cell` pixels as RGBA: sharp edges everywhere. */
function board(width: number, height: number, cell: number, dark = 0, light = 255): Uint8ClampedArray {
  const pixels = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const value = (Math.floor(x / cell) + Math.floor(y / cell)) % 2 === 0 ? dark : light;
      pixels.set([value, value, value, 255], (y * width + x) * 4);
    }
  }
  return pixels;
}

// The module is built by `just wasm`; without it these tests cannot run.
describe.skipIf(!moduleBuilt)("the domain module in the page", () => {
  beforeEach(() => setDomainModule(null));

  it("says complete for the sample visit, by the sources the mock serves", async () => {
    const answer = await decide(EVIDENCE);
    expect(answer).toMatchObject({ complete: true, items: [], marks: [] });
  });

  it("lists what is unmet in the order of the steps, each with its sentence", async () => {
    const { "old-reading": _reading, marks: _marks, ...rest } = EVIDENCE;
    const answer = await decide({ ...rest, "old-serial": { scan: "1ESY1160999999" }, "new-photo": photo(false) });
    expect(answer.complete).toBe(false);
    expect(answer.items.map((item) => [item.capture, item.code])).toEqual([
      ["old-serial", "mismatch"],
      ["old-reading", "missing"],
      ["new-photo", "check-failed"],
      ["marks", "missing"],
    ]);
    expect(answer.items[0]).toMatchObject({ step: "old-meter", expected: "1ESY1160123456", actual: "1ESY1160999999" });
    for (const item of answer.items) expect(item.sentence).not.toBe("");
  });

  it("takes a label's identification number for the serial, and a kept photo with a mark", async () => {
    const answer = await decide({ ...EVIDENCE, "old-serial": { scan: "{V1\r\nAA1ESY1160123456\r\nAB2024\r\n}" }, "new-photo": photo(false, "Zu dunkel im Raum") });
    expect(answer.complete).toBe(true);
    expect(answer.marks).toMatchObject([{ code: "photo-kept", capture: "new-photo", reason: "Zu dunkel im Raum" }]);
  });

  it("names the register whose reading is missing or no number", async () => {
    const answer = await decide({ ...EVIDENCE, "new-reading": { reading: { "1.8.1": "12,5" } } });
    expect(answer.items.map((item) => [item.capture, item.register, item.code])).toEqual([
      ["new-reading", "1.8.1", "not-a-number"],
      ["new-reading", "1.8.2", "missing"],
    ]);
  });

  it("measures pixels: sharp edges high, a flat picture nothing, a dark one dark", async () => {
    const sharp = await measure(board(640, 480, 8), 640, 480);
    expect(sharp?.sharpness).toBeGreaterThan(1000);
    expect(sharp?.brightness).toBeGreaterThan(100);
    const flat = await measure(new Uint8ClampedArray(640 * 480 * 4).fill(128), 640, 480);
    expect(flat).toEqual({ sharpness: 0, brightness: 128 });
    const dark = await measure(board(640, 480, 8, 0, 30), 640, 480);
    expect(dark?.brightness).toBeLessThan(40);
  });

  it("measures nothing for a picture outside the sizes the service takes", async () => {
    expect(await measure(board(200, 100, 4), 200, 100)).toBeNull();
    expect(await measure(new Uint8ClampedArray(12), 640, 480)).toBeNull();
  });
});
