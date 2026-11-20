import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Schemas } from "../../api/client";
import { translate, type T } from "../../i18n";
import * as db from "../../mocks/db";
import { renderAt } from "../../test/render";
import { faultText, mappingNotices, resultSentence, uncoveredSentence } from "./sentences";

const t: T = (key, params) => translate("de", key, params);
const sample = () => db.check(db.upload("liste.csv").id);

describe("the words of a check", () => {
  it("says 37 of 40 before anything else", () => {
    expect(resultSentence(t, sample().summary)).toBe("37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich.");
  });

  it("speaks of one row in the singular and of none plainly", () => {
    const summary = { ready: 1, created: 0, existing: 0, conflict: 0, refused: 1, uncovered: 0 };
    expect(resultSentence(t, summary)).toBe("1 von 2 Zeilen sind bereit. 1 Zeile braucht dich.");
    expect(resultSentence(t, { ...summary, refused: 0 })).toBe("1 von 1 Zeile ist bereit. Keine Zeile braucht dich.");
  });

  it("names row, column, value and reason of a fault", () => {
    const rows = sample().rows.filter((row) => row.outcome === "refused");
    expect(rows.map((row) => faultText(t, row, row.faults[0]))).toEqual([
      "Zeile 12 · PLZ · 4814 — Die Postleitzahl hat fünf Ziffern.",
      "Zeile 23 · Fällig bis · 31.02.2027 — Dieses Datum gibt es nicht.",
      "Zeile 31 · Auftragsnummer · leer — Die Auftragsnummer fehlt.",
    ]);
  });

  it("says a conflict without a fault of its own", () => {
    const row: Schemas["RowResult"] = { row: 7, reference: "PM-1", outcome: "conflict", covered: true, faults: [] };
    expect(faultText(t, row, undefined)).toBe("Zeile 7 — Die Auftragsnummer gibt es schon mit anderen Angaben. Nichts wird überschrieben.");
  });

  it("makes an uncovered row a notice that names the postcode", () => {
    expect(uncoveredSentence(t, sample())).toBe("1 Auftrag liegt in 48231; dafür gibt es keinen Rahmenvertrag. Er landet im Eingang.");
  });
});

describe("the words above the mapping", () => {
  it("states each missing required field and each column without a field", () => {
    const view = db.upload("liste.csv");
    const changed = db.map(view.id, { ...view.mapping, "8": null });
    expect(mappingNotices(t, changed).map((notice) => notice.text)).toEqual([
      "Für ‚Fällig bis‘ fehlt noch eine Spalte.",
      "Die Spalte ‚Fällig bis‘ ist keinem Feld zugeordnet.",
    ]);
  });

  it("is silent when every column is recognised", () => {
    expect(mappingNotices(t, db.upload("liste.csv"))).toEqual([]);
  });
});

describe("the import page", () => {
  it("shows a remembered mapping's notice", async () => {
    const first = db.upload("liste.csv");
    db.map(first.id, first.mapping);
    const second = db.upload("liste.csv");
    renderAt(`/desk/import?arrival=${second.id}`);
    expect(await screen.findByText("Wie beim letzten Mal zugeordnet.")).toBeInTheDocument();
  });

  it("does not check while a required field has no column, and says which", async () => {
    const view = db.upload("liste.csv");
    db.map(view.id, { ...view.mapping, "8": null });
    const { user, router } = renderAt(`/desk/import?arrival=${view.id}`);
    await user.click(await screen.findByRole("button", { name: "Prüfen" }));
    expect(screen.getByText("Für ‚Fällig bis‘ fehlt noch eine Spalte.", { selector: "li" })).toBeInTheDocument();
    expect(router.state.location.search).toEqual({ arrival: view.id });
    await waitFor(() => expect(document.getElementById("mapping-notices")).toHaveFocus());
  });

  it("walks from the mapping to the result and puts the focus on the sentence", async () => {
    const { user } = renderAt(`/desk/import?arrival=${db.upload("liste.csv").id}`);
    expect(await screen.findByText("Alle Spalten erkannt.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Prüfen" }));
    const sentence = await screen.findByRole("heading", { name: "37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich." });
    await waitFor(() => expect(sentence).toHaveFocus());
    expect(screen.getByText("0 sind schon vorhanden")).toBeInTheDocument();
    const faults = screen.getAllByRole("list").find((list) => within(list).queryByText("Die Postleitzahl hat fünf Ziffern."));
    expect(faults && within(faults).getAllByRole("listitem")).toHaveLength(3);
    expect(db.jobs(new URLSearchParams()).items).toHaveLength(0);

    await user.click(screen.getByRole("button", { name: "37 Aufträge importieren" }));
    expect(await screen.findByRole("heading", { name: "37 Aufträge importiert." })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Abrufen" })).toBeInTheDocument();
    expect(db.jobs(new URLSearchParams()).items).toHaveLength(37);
  });
});
