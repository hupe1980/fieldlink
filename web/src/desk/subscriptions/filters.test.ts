import { describe, expect, it } from "vitest";
import { AREAS, areasOf, filtersOf, holds } from "./filters";

describe("areas as filters", () => {
  it("reads back every choice it makes, and nothing else as areas", () => {
    for (const area of AREAS) expect(areasOf(filtersOf([area]))).toEqual([area]);
    expect(areasOf(filtersOf(["job", "visit"]))).toEqual(["job", "visit"]);
    // Every visit fact, `job.submitted` included, by its role contract.
    expect(filtersOf(["appointment"])).toEqual([{ exact: { dataschema: "urn:open-utility-stack:appointment:1" } }]);
    expect(areasOf(filtersOf(["appointment", "statement"]))).toEqual(["appointment", "statement"]);
    // Every event alone stands for all.
    expect(filtersOf(["job", ""])).toEqual([{ prefix: { type: "de.fieldlink." } }]);
    expect(filtersOf([])).toEqual([]);
    // Two filters side by side must both hold: that is no choice of areas.
    expect(areasOf([{ prefix: { type: "de.fieldlink.job." } }, { prefix: { type: "de.fieldlink.visit." } }])).toBeNull();
    expect(areasOf([{ prefix: { type: "de.fieldlink.job" } }])).toBeNull();
    expect(areasOf([{ prefix: { type: "de.fieldlink.job.", subject: "PM-" } }])).toBeNull();
    expect(areasOf([{ any: [{ prefix: { type: "de.fieldlink.job." } }] }])).toBeNull();
    expect(areasOf([{ sql: "type LIKE 'de.fieldlink.%'" }])).toBeNull();
  });
});

describe("evaluating a filter", () => {
  const event = { type: "de.fieldlink.job.created", subject: "PM-1", dataschema: "urn:x" };

  it("holds as the Subscriptions API says, and leaves an expression to the service", () => {
    expect(holds({ exact: { type: "de.fieldlink.job.created", subject: "PM-1" } }, event)).toBe(true);
    expect(holds({ exact: { subject: "PM-2" } }, event)).toBe(false);
    expect(holds({ suffix: { type: ".created" } }, event)).toBe(true);
    expect(holds({ prefix: { missing: "x" } }, event)).toBe(false);
    expect(holds({ all: [{ prefix: { type: "de." } }, { not: { exact: { subject: "PM-1" } } }] }, event)).toBe(false);
    expect(holds({ any: [{ exact: { subject: "PM-2" } }, { prefix: { subject: "PM" } }] }, event)).toBe(true);
    expect(holds({ sql: "subject = 'PM-1'" }, event)).toBeUndefined();
    expect(holds({ not: { sql: "TRUE" } }, event)).toBeUndefined();
  });
});
