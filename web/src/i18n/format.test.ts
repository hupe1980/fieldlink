import { describe, expect, it } from "vitest";
import { de } from "./de";
import { en } from "./en";
import { formatAgreed, formatCents, formatDate, formatDateTime, formatMoney, formatNumber, formatPostcodes, formatWeekday, lastDay } from "./format";
import { translate } from "./index";

const plain = (text: string) => text.replace(/\u00a0/g, " ");

describe("German formats", () => {
  it("groups thousands with a dot", () => expect(formatNumber(5400)).toBe("5.400"));
  it("writes a calendar day as it was written, in any zone", () => {
    expect(formatDate("2027-01-31")).toBe("31.01.2027");
    expect(formatWeekday("2026-11-26")).toBe("Do, 26.11.2026");
  });
  it("reads an instant in Europe/Berlin", () => {
    expect(formatDate("2026-12-31T23:30:00Z")).toBe("01.01.2027");
    expect(formatDateTime("2026-11-19T07:00:00Z")).toBe("Do, 19.11.2026 08:00");
  });
  it("shows a deadline by its last day, not by the instant it is over", () => {
    expect(formatWeekday(lastDay("2026-11-26T23:00:00Z"))).toBe("Do, 26.11.2026");
    expect(formatDate(lastDay("2026-07-01T22:00:00Z"))).toBe("01.07.2026");
    expect(formatDate(lastDay("2026-11-26"))).toBe("26.11.2026");
    expect(lastDay("")).toBe("");
  });
  it("writes money from the exact decimal", () => {
    expect(plain(formatMoney("38.50"))).toBe("38,50 €");
    expect(plain(formatMoney("1234.56"))).toBe("1.234,56 €");
    expect(plain(formatMoney("0.10"))).toBe("0,10 €");
  });
  it("writes money from integer cents without a float", () => {
    expect(formatCents(3850)).toBe("38,50 €");
    expect(formatCents(123456)).toBe("1.234,56 €");
    expect(formatCents(5)).toBe("0,05 €");
    expect(formatCents(0)).toBe("0,00 €");
    expect(formatCents(-1200)).toBe("-12,00 €");
    expect(formatCents(9_999_999_999_999)).toBe("99.999.999.999,99 €");
    expect(formatCents(0.5)).toBe("");
  });
  it("writes an agreed day as precisely as it was agreed", () => {
    expect(formatAgreed({ on: "2026-12-01", from: "08:00", until: "10:00", half_day: null })).toBe("Di, 01.12.2026, 08:00–10:00");
    expect(formatAgreed({ on: "2026-12-01", from: null, until: null, half_day: "morning" })).toBe("Di, 01.12.2026, vormittags");
    expect(formatAgreed({ on: "2026-12-01", from: null, until: null, half_day: "afternoon" })).toBe("Di, 01.12.2026, nachmittags");
    expect(formatAgreed({ on: "2026-12-01", from: null, until: null, half_day: null })).toBe("Di, 01.12.2026");
  });
  it("writes a postcode range", () => {
    expect(formatPostcodes(["48149", "48143", "48145"])).toBe("48143–48149");
    expect(formatPostcodes(["48231"])).toBe("48231");
  });
});

describe("the catalogues", () => {
  const keys = (node: object, prefix = ""): string[] =>
    Object.entries(node).flatMap(([key, value]) => (typeof value === "string" ? [`${prefix}${key}`] : keys(value as object, `${prefix}${key}.`)));
  it("English has every German key and no other", () => expect(keys(en)).toEqual(keys(de)));
  it("chooses singular and plural and writes numbers the German way", () => {
    expect(translate("de", "import.commit", { count: 1 })).toBe("1 Auftrag importieren");
    expect(translate("de", "import.commit", { count: 5400 })).toBe("5.400 Aufträge importieren");
  });
  it("addresses nobody formally", () => expect(keys(de).map((key) => translate("de", key as never)).filter((text) => /\b(Sie|Ihnen|Ihre[mnrs]?)\b/.test(text))).toEqual([]));
});
