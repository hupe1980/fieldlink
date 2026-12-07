import { describe, expect, it } from "vitest";
import { calendar, fold, text, uidOf } from "./ics";

const stamp = new Date("2026-12-07T09:30:00Z");
const base = { uid: "u@fieldlink", stamp, summary: "Zählerwechsel; Elektro Meier, GmbH", description: "Fragen?\n0800 1234 560" };

describe("the calendar entry", () => {
  it("is all-day for a half day and never invents a window", () => {
    const file = calendar({ ...base, agreed: { on: "2026-12-15", from: null, until: null, half_day: "morning" } });
    expect(file).toContain("DTSTART;VALUE=DATE:20261215\r\n");
    expect(file).toContain("DTEND;VALUE=DATE:20261216\r\n");
    expect(file).not.toContain("VTIMEZONE");
    expect(file).not.toMatch(/T0800|T1200/);
    expect(file).toContain("TRANSP:TRANSPARENT");
    expect(file.endsWith("END:VCALENDAR\r\n")).toBe(true);
    expect(file.split("\r\n").every((line) => !line.includes("\n"))).toBe(true);
  });

  it("is timed in Europe/Berlin for a window, with the zone's rules", () => {
    const file = calendar({ ...base, agreed: { on: "2026-12-31", from: "08:00", until: "10:00", half_day: null } });
    expect(file).toContain("DTSTART;TZID=Europe/Berlin:20261231T080000\r\n");
    expect(file).toContain("DTEND;TZID=Europe/Berlin:20261231T100000\r\n");
    expect(file).toContain("TZID:Europe/Berlin\r\nBEGIN:DAYLIGHT");
    expect(file).toContain("DTSTAMP:20261207T093000Z");
    expect(file).toContain("SUMMARY:Zählerwechsel\\; Elektro Meier\\, GmbH");
    expect(file).toContain("DESCRIPTION:Fragen?\\n0800 1234 560");
  });

  it("ends a day entry on the next day across a month and a year", () => {
    expect(calendar({ ...base, agreed: { on: "2026-12-31", from: null, until: null, half_day: null } })).toContain("DTEND;VALUE=DATE:20270101");
  });
});

describe("content lines", () => {
  it("escape text and fold at 75 octets without splitting a character", () => {
    expect(text("a\\b;c,d\ne")).toBe("a\\\\b\\;c\\,d\\ne");
    const long = `SUMMARY:${"ä".repeat(60)}`;
    const folded = fold(long).split("\r\n");
    const encoder = new TextEncoder();
    for (const [index, line] of folded.entries()) {
      expect(encoder.encode(line).length).toBeLessThanOrEqual(75);
      if (index > 0) expect(line.startsWith(" ")).toBe(true);
    }
    expect(folded.map((line, index) => (index ? line.slice(1) : line)).join("")).toBe(long);
  });

  it("names the entry by a digest of the key, never the key", async () => {
    const key = "A".repeat(43);
    const uid = await uidOf(key);
    expect(uid).toMatch(/^[0-9a-f]{32}@fieldlink$/);
    expect(uid).not.toContain(key.slice(0, 8));
    expect(await uidOf(key)).toBe(uid);
  });
});
