// The words of the import: what a check found, said before any table.
import type { Schemas } from "../../api/client";
import type { T } from "../../i18n";
import { formatList } from "../../i18n/format";

type Result = Schemas["ArrivalResult"];
type Row = Schemas["RowResult"];
type View = Schemas["ArrivalView"];

/** How many rows the list has, and how many of them need a person. */
export const totals = (summary: Result["summary"]) => {
  const need = summary.refused + summary.conflict;
  return { ready: summary.ready, need, total: summary.ready + summary.created + summary.existing + need };
};

/** „37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich." */
export function resultSentence(t: T, summary: Result["summary"]): string {
  const { ready, need, total } = totals(summary);
  return `${t("import.resultReady", { ready, count: total })} ${need === 0 ? t("import.resultNone") : t("import.resultNeed", { count: need })}`;
}

/** „Zeile 12 · PLZ · 4814 — Die Postleitzahl hat fünf Ziffern.", in its parts. */
export function faultLine(t: T, row: Row, fault: Row["faults"][number] | undefined) {
  return {
    row: row.row === undefined ? (row.reference ?? "") : t("import.row", { row: row.row }),
    header: fault?.header ?? "",
    value: fault ? fault.value || t("import.emptyValue") : "",
    sentence: fault?.sentence ?? t("import.conflict"),
  };
}

/** The same as one string, as a screen reader and a test read it. */
export function faultText(t: T, row: Row, fault: Row["faults"][number] | undefined): string {
  const line = faultLine(t, row, fault);
  return `${[line.row, line.header, line.value].filter(Boolean).join(" · ")} — ${line.sentence}`;
}

/** The notice for valid rows no framework covers; it names the postcodes when the result carries them. */
export function uncoveredSentence(t: T, result: Result): string | null {
  const count = result.summary.uncovered;
  if (count === 0) return null;
  const postcodes = (result.uncovered ?? []).map((entry) => entry.postcode);
  return postcodes.length > 0 && postcodes.every((postcode) => postcode !== null) ? t("import.uncoveredIn", { count, postcodes: formatList(postcodes) }) : t("import.uncovered", { count });
}

/** What stands above the mapping table: one sentence per missing field and per column without a field. */
export function mappingNotices(t: T, view: View): { kind: "remembered" | "missing" | "unmapped"; text: string }[] {
  return [
    ...(view.mapping_remembered ? [{ kind: "remembered" as const, text: t("import.remembered") }] : []),
    ...view.missing_required.map((field) => ({ kind: "missing" as const, text: t("import.missing", { field: t(`import.fields.${field}`) }) })),
    ...view.headers
      .filter((column) => !view.mapping[String(column.index)])
      .map((column) => ({ kind: "unmapped" as const, text: t("import.unmapped", { header: column.header }) })),
  ];
}
