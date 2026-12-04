import { afterEach, describe, expect, it } from "vitest";
import { codeReader, scanFits, serialOf } from "./scan";

// The cases of the service's own tests for `scan::serial_of`: both must agree.
describe("the serial inside a scan", () => {
  it("is the identification number of a label frame", () => {
    expect(serialOf("{V1\r\nAA1ESY1160123456\r\n}")).toBe("1ESY1160123456");
    expect(serialOf("  {V1\r\nAA1EMH0002882156\r\nAB2024\r\nAC0815\r\n}\r\n")).toBe("1EMH0002882156");
    expect(serialOf("{V1\nAA1ESY1160123456\n}")).toBe("1ESY1160123456");
    expect(serialOf("{V1\r\nAB2024\r\nAA 7 \r\n}")).toBe("7");
  });

  it.each(["{V1\r\nAB2024\r\n}", "{V1\r\nAA\r\n}", "{V1\r\nAA  \r\n}", "{V1\r\n}", "{V1}", "{V2\r\nAA1ESY1160123456\r\n}", "{V1\r\nAA1ESY1160123456", "{V1 \r\nAA1ESY1160123456\r\n}", "x{V1\r\nAA1ESY1160123456\r\n}"])(
    "is the text itself for a frame without the field: %j",
    (text) => expect(serialOf(text)).toBe(text),
  );

  it("is anything else without its surrounding blanks", () => {
    expect(serialOf("1ESY1160123456")).toBe("1ESY1160123456");
    expect(serialOf("  1ESY1160123456\r\n")).toBe("1ESY1160123456");
    expect(serialOf("AA1ESY1160123456")).toBe("AA1ESY1160123456");
    expect(serialOf("")).toBe("");
    expect(serialOf(" \t\r\n")).toBe("");
    expect(serialOf("a b")).toBe("a b");
    expect(serialOf("1esy1160123456")).toBe("1esy1160123456");
  });

  it("takes the first field only, and reads the longest scan whole", () => {
    expect(serialOf("{V1\r\nAA\r\nAA7\r\n}")).toBe("{V1\r\nAA\r\nAA7\r\n}");
    const label = `{V1\r\n${"AB".repeat(2000)}\r\nAA1ESY1160123456\r\n}`;
    expect(scanFits(label)).toBe(true);
    expect(serialOf(label)).toBe("1ESY1160123456");
    expect(scanFits("ä".repeat(2049))).toBe(false);
  });
});

describe("reading codes", () => {
  afterEach(() => delete (globalThis as { BarcodeDetector?: unknown }).BarcodeDetector);

  it("is not offered by a browser without a reader", async () => {
    expect(await codeReader()).toBeNull();
  });

  it("asks the browser which formats it reads and wants only a label's", async () => {
    let asked: string[] = [];
    (globalThis as { BarcodeDetector?: unknown }).BarcodeDetector = class {
      static getSupportedFormats = () => Promise.resolve(["ean_13", "data_matrix", "qr_code"]);
      constructor(options: { formats: string[] }) {
        asked = options.formats;
      }
      detect = () => Promise.resolve([]);
    };
    expect(await codeReader()).not.toBeNull();
    expect(asked).toEqual(["data_matrix", "qr_code"]);
  });

  it("is not offered when the reader knows none of a label's formats", async () => {
    (globalThis as { BarcodeDetector?: unknown }).BarcodeDetector = class {
      static getSupportedFormats = () => Promise.resolve(["ean_13"]);
    };
    expect(await codeReader()).toBeNull();
  });
});
