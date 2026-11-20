import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import * as db from "../../mocks/db";
import * as money from "../../mocks/money";
import { seedAccepted, seedFailedVisit, seedSealed, seedWaiting } from "../../mocks/seed";
import { renderAt } from "../../test/render";

const STREET = "/f/strasse/48143/Hauptstraße";
const enter = () => localStorage.setItem("fieldlink.firm", db.world.db.firmLink?.key ?? "");

describe("the firm's money", () => {
  it("shows a submitted job's amount and acceptance date in the street and in its panel", async () => {
    const { plain } = seedWaiting();
    enter();
    renderAt(`${STREET}?auftrag=${plain.id}`);
    const cells = await screen.findAllByText("38,50 € · Abnahme bis 03.12.2026");
    expect(cells.length).toBeGreaterThan(0);
    const panel = await screen.findByRole("dialog");
    expect(await within(panel).findByText("38,50 € · Abnahme bis 03.12.2026 · Abrechnung KW 49 · zahlbar bis 25.12.2026.")).toBeInTheDocument();
    expect(within(panel).getByRole("link", { name: "Akte ansehen" })).toHaveAttribute("href", `/f/akte/${plain.id}`);
    expect(within(panel).queryByText(/Stichprobe|vorgemerkt/)).not.toBeInTheDocument();
  });

  it("says a customer's failed visit earns a wasted trip", async () => {
    const { job } = seedFailedVisit();
    enter();
    renderAt(`${STREET}?auftrag=${job.id}`);
    const panel = await screen.findByRole("dialog");
    expect(await within(panel).findByText(/^12,00 € Fehlfahrt · Besuch 1 am 19\.11\.2026 gescheitert, verantwortlich: Kunde\./)).toBeInTheDocument();
  });

  it("says „Nicht vergütet“ for a failed visit nobody is responsible for", async () => {
    const { job } = seedFailedVisit();
    const row = db.world.db.visits.find((candidate) => candidate.job_id === job.id);
    if (row?.end) row.end = { outcome: "nobody-home", reason: null, note: null, photo: null };
    enter();
    renderAt(`${STREET}?auftrag=${job.id}`);
    const panel = await screen.findByRole("dialog");
    expect(await within(panel).findByText("Nicht vergütet: Besuch 1 am 19.11.2026 gescheitert, verantwortlich: niemand.")).toBeInTheDocument();
  });

  it("shows the rework band of a returned job", async () => {
    const { plain } = seedWaiting();
    money.decide(plain.id, { decision: "object", defects: ["serial-mismatch", "photo-unusable"], note: "Bitte neu fotografieren" });
    enter();
    renderAt(`${STREET}?auftrag=${plain.id}`);
    const panel = await screen.findByRole("dialog");
    expect(await within(panel).findByText("Nacharbeit nötig (1. Rückgabe): Zählernummer stimmt nicht, Foto nicht verwertbar.")).toBeInTheDocument();
    expect(within(panel).getAllByText("Bitte neu fotografieren").length).toBeGreaterThan(0);
    expect(within(panel).getByRole("button", { name: "Zuteilen" })).toBeInTheDocument();
  });

  it("lists an open statement as provisional with its sealing day, and „Warum?“ explains a line", async () => {
    seedAccepted();
    enter();
    const { user } = renderAt("/f/abrechnung");
    expect(await screen.findByRole("heading", { level: 1, name: "Eure Abrechnungen" })).toBeInTheDocument();
    const row = (await screen.findByRole("link", { name: "KW 49/2026" })).closest("tr") as HTMLElement;
    expect(within(row).getByText("vorläufig")).toBeInTheDocument();
    expect(within(row).getByText("am 11.12.2026")).toBeInTheDocument();
    await user.click(within(row).getByRole("link", { name: "KW 49/2026" }));
    expect(await screen.findByText("Vorläufig: 1 Posten, 38,50 €. Wird am 11.12.2026 abgeschlossen.")).toBeInTheDocument();
    await user.click(await screen.findByRole("link", { name: /^Warum\? PM-/ }));
    expect(await screen.findByRole("dialog", { name: "Warum 38,50 €?" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "CSV herunterladen" })).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Als bezahlt eintragen" })).not.toBeInTheDocument();
  });

  it("asks for a reason, and a description for „Anderes“, before an objection goes out; then marks the line", async () => {
    const { job } = seedAccepted();
    enter();
    const { user } = renderAt(`/f/abrechnung/elektro-meier-2026-w49`);
    await user.click(await screen.findByRole("link", { name: `Widersprechen: ${job.reference}, Erledigt` }));
    const sheet = await screen.findByRole("dialog", { name: `Widerspruch zu ${job.reference}` });
    expect(within(sheet).getByText(/Die Abrechnung wird trotzdem am 11\.12\.2026 abgeschlossen; euer Widerspruch bleibt dabei\./)).toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Widerspruch senden" }));
    expect(await within(sheet).findByText("Bitte einen Grund wählen.")).toBeInTheDocument();
    await user.click(within(sheet).getByRole("radio", { name: "Anderes" }));
    await user.click(within(sheet).getByRole("button", { name: "Widerspruch senden" }));
    expect(await within(sheet).findByText("Bitte kurz beschreiben, was nicht stimmt.")).toBeInTheDocument();
    expect(db.world.db.lineObjections).toEqual([]);
    await user.type(within(sheet).getByRole("textbox", { name: "Beschreibung" }), "Der Zuschlag fehlt.");
    await user.click(within(sheet).getByRole("button", { name: "Widerspruch senden" }));
    await waitFor(() => expect(db.world.db.lineObjections).toHaveLength(1));
    expect(await screen.findByText("Widersprochen am 04.12.2026")).toBeInTheDocument();
    expect(screen.getByText("Der Zuschlag fehlt.")).toBeInTheDocument();
  });

  it("asks for a description when a job is missing", async () => {
    seedAccepted();
    enter();
    const { user } = renderAt(`/f/abrechnung/elektro-meier-2026-w49?widerspruch=fehlt`);
    const sheet = await screen.findByRole("dialog", { name: "Es fehlt ein Auftrag" });
    await user.click(within(sheet).getByRole("button", { name: "Widerspruch senden" }));
    expect(await within(sheet).findByText("Bitte kurz beschreiben, was nicht stimmt.")).toBeInTheDocument();
  });

  it("shows the paid day of a paid statement", async () => {
    const { statementId } = seedSealed();
    money.paid(statementId, "2026-12-11");
    enter();
    renderAt(`/f/abrechnung/${statementId}`);
    expect(await screen.findByText(/Bezahlt am 11\.12\.2026\./)).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByText("11.12.2026").length).toBeGreaterThan(0));
  });
});
