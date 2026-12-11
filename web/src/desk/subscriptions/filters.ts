// A subscription's CloudEvents Subscriptions API filters as the Desk makes and reads
// them: one filter per area, several in one `any`, because the filters of a list
// must all hold.
import type { MessageKey, T } from "../../i18n";

/** What every type of the service starts with. */
export const NAMESPACE = "de.fieldlink.";

/** The role contract every visit fact is published as, whatever its type. */
export const APPOINTMENT = "urn:open-utility-stack:appointment:1";

/** The areas a subscription is made of here, widest first; `""` is every event. */
export const AREAS = ["", "appointment", "job", "visit", "package", "statement", "work-order", "erasure"] as const;
export type Area = (typeof AREAS)[number];
export type Filter = Record<string, unknown>;

const WORD: Record<Area, MessageKey> = {
  "": "abos.area.all",
  appointment: "abos.area.appointment",
  job: "abos.area.job",
  visit: "abos.area.visit",
  package: "abos.area.package",
  statement: "abos.area.statement",
  "work-order": "abos.area.workOrder",
  erasure: "abos.area.erasure",
};

export const areaLabel = (t: T, area: Area): string => t(WORD[area]);

const isObject = (value: unknown): value is Filter => typeof value === "object" && value !== null && !Array.isArray(value);

/** An area's one filter: the appointment facts by their schema, every other area by its type's prefix. */
const filterOf = (area: Area): Filter =>
  area === "appointment" ? { exact: { dataschema: APPOINTMENT } } : { prefix: { type: area ? `${NAMESPACE}${area}.` : NAMESPACE } };

/** The filters of the chosen areas: every event alone stands for all; one area alone, several in `any`. */
export function filtersOf(areas: readonly Area[]): Filter[] {
  if (areas.length === 0) return [];
  if (areas.includes("")) return [filterOf("")];
  return areas.length === 1 ? [filterOf(areas[0] ?? "")] : [{ any: areas.map(filterOf) }];
}

// Written by this module, so key order is fixed and a text comparison is exact.
const areaOf = (filter: unknown): Area | null => AREAS.find((area) => JSON.stringify(filterOf(area)) === JSON.stringify(filter)) ?? null;

/** The areas a list was made of, or `null` when it says more than areas can. */
export function areasOf(filters: readonly unknown[]): Area[] | null {
  if (filters.length !== 1) return null;
  const [only] = filters;
  const single = areaOf(only);
  if (single !== null) return [single];
  if (!isObject(only) || Object.keys(only).length !== 1 || !Array.isArray(only.any) || only.any.length < 2) return null;
  const areas = (only.any as unknown[]).map(areaOf);
  return areas.every((area): area is Area => area !== null) ? areas : null;
}

/** A list in words: its areas, or „Eigener Filter". */
export const filtersLabel = (t: T, filters: readonly unknown[]): string => {
  const areas = areasOf(filters);
  return areas ? areas.map((area) => areaLabel(t, area)).join(", ") : t("abos.custom");
};

/** Whether `filter` holds for an event's attributes, for the dialects without an expression language. `undefined` for `sql`. */
export function holds(filter: unknown, attributes: Record<string, unknown>): boolean | undefined {
  if (!isObject(filter)) return false;
  const [dialect, value] = Object.entries(filter)[0] ?? [];
  const each = (test: (actual: string, wanted: string) => boolean) =>
    isObject(value) && Object.entries(value).every(([name, wanted]) => typeof attributes[name] === "string" && typeof wanted === "string" && test(attributes[name], wanted));
  const nested = (list: unknown) => (Array.isArray(list) ? list.map((inner) => holds(inner, attributes)) : [false]);
  switch (dialect) {
    case "exact":
      return each((actual, wanted) => actual === wanted);
    case "prefix":
      return each((actual, wanted) => actual.startsWith(wanted));
    case "suffix":
      return each((actual, wanted) => actual.endsWith(wanted));
    case "all": {
      const results = nested(value);
      return results.includes(undefined) ? undefined : results.every(Boolean);
    }
    case "any": {
      const results = nested(value);
      return results.includes(undefined) ? undefined : results.some(Boolean);
    }
    case "not": {
      const inner = holds(value, attributes);
      return inner === undefined ? undefined : !inner;
    }
    default:
      return undefined;
  }
}
