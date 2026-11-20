import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import * as db from "../../mocks/db";
import * as money from "../../mocks/money";
import { seedAccepted, seedWaiting } from "../../mocks/seed";
import { renderAt } from "../../test/render";

describe("a submitted job's acceptance", () => {
  it("shows the notice, the date it waits for, the money it expects and the way to its Akte", async () => {
    const { plain } = seedWaiting();
    renderAt(`/desk/auftraege/${plain.id}`);
    const section = (await screen.findByRole("heading", { level: 2, name: "Abnahme" })).closest("section") as HTMLElement;
    expect(within(section).getByText(/bittet um Abnahme bis zum 03\.12\.2026/)).toBeInTheDocument();
    expect(within(section).getByText("Wartet auf Abnahme bis 03.12.2026 (noch 11 Arbeitstage).")).toBeInTheDocument();
    const money = (screen.getByRole("heading", { level: 2, name: "Geld" }).closest("section")) as HTMLElement;
    expect(within(money).getByText("38,50 € · Abnahme bis 03.12.2026 · Abrechnung KW 49 · zahlbar bis 25.12.2026.")).toBeInTheDocument();
    expect(within(money).getByText("erwartet")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Akte" })).toHaveAttribute("href", `/desk/auftraege/${plain.id}/akte`);
  });

  it("„Mangel melden“ names what is missing at the fields and sends nothing", async () => {
    const { plain } = seedWaiting();
    const { user } = renderAt(`/desk/auftraege/${plain.id}?mangel=1`);
    const sheet = await screen.findByRole("dialog", { name: "Mangel melden" });
    expect(within(sheet).getByText(`Der Auftrag geht zur Nacharbeit an Elektro Meier GmbH. Die Firma sieht die Mängel und deine Beschreibung.`)).toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Zurückgeben" }));
    expect(await within(sheet).findByText("Bitte mindestens einen Mangel nennen.")).toBeInTheDocument();
    await user.click(within(sheet).getByRole("checkbox", { name: "Anderer Mangel" }));
    await user.click(within(sheet).getByRole("button", { name: "Zurückgeben" }));
    expect(within(sheet).getByRole("textbox", { name: "Beschreibung" })).toHaveAccessibleDescription(/Bitte den Mangel kurz beschreiben\./);
    expect(db.job(plain.id).state).toBe("submitted");
  });

  it("returns a job with its defects and note, and shows the return", async () => {
    const { plain } = seedWaiting();
    const { user } = renderAt(`/desk/auftraege/${plain.id}?mangel=1`);
    const sheet = await screen.findByRole("dialog", { name: "Mangel melden" });
    await user.click(within(sheet).getByRole("checkbox", { name: "Zählernummer stimmt nicht" }));
    await user.type(within(sheet).getByRole("textbox", { name: "Beschreibung" }), "Foto zeigt einen anderen Zähler");
    expect(within(sheet).getByText(/31 von 500/)).toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Zurückgeben" }));
    expect(await screen.findByText(`Auftrag ${plain.reference} geht zur Nacharbeit an Elektro Meier GmbH.`, { selector: "span" })).toBeInTheDocument();
    expect(screen.getByText("Zurückgegeben am 19.11.2026: Zählernummer stimmt nicht.")).toBeInTheDocument();
    expect(screen.getByText("Foto zeigt einen anderen Zähler")).toBeInTheDocument();
    expect(db.job(plain.id)).toMatchObject({ state: "placed", returns: 1 });
  });

  it("accepts with a reserved defect under „Unter Vorbehalt abnehmen“", async () => {
    const { plain } = seedWaiting();
    const { user } = renderAt(`/desk/auftraege/${plain.id}`);
    await user.click(await screen.findByRole("link", { name: "Abnehmen" }));
    const dialog = await screen.findByRole("alertdialog", { name: `Auftrag ${plain.reference} abnehmen?` });
    expect(within(dialog).getByRole("button", { name: "Abnehmen" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("checkbox", { name: "Foto nicht verwertbar" }));
    await user.click(within(dialog).getByRole("button", { name: "Unter Vorbehalt abnehmen" }));
    expect(await screen.findByText("Abgenommen am 19.11.2026 (von einer Person).")).toBeInTheDocument();
    expect(screen.getByText("Vorbehalten: Foto nicht verwertbar.")).toBeInTheDocument();
  });

  it("shows the service's sentence when the job was accepted meanwhile", async () => {
    const { plain } = seedWaiting();
    const { user } = renderAt(`/desk/auftraege/${plain.id}?mangel=1`);
    const sheet = await screen.findByRole("dialog", { name: "Mangel melden" });
    money.decide(plain.id, { decision: "accept", defects: [], note: null });
    await user.click(within(sheet).getByRole("checkbox", { name: "Einbau fehlerhaft" }));
    await user.click(within(sheet).getByRole("button", { name: "Zurückgeben" }));
    expect(await within(sheet).findByText("Der Auftrag ist seit dem 19.11.2026 abgenommen.")).toBeInTheDocument();
  });

  it("says when and how an accepted job was accepted", async () => {
    const { job } = seedAccepted();
    renderAt(`/desk/auftraege/${job.id}`);
    expect(await screen.findByText("Abgenommen am 03.12.2026 (Frist abgelaufen).")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("link", { name: "Abnehmen" })).not.toBeInTheDocument());
  });
});
