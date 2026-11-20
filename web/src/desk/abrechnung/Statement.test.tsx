import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import * as db from "../../mocks/db";
import * as money from "../../mocks/money";
import { seedAccepted, seedSealed } from "../../mocks/seed";
import { renderAt } from "../../test/render";

describe("Abrechnung", () => {
  it("says there is none yet", async () => {
    renderAt("/desk/abrechnung");
    expect(await screen.findByRole("heading", { name: "Noch keine Abrechnung. Die erste entsteht mit dem ersten abgenommenen Auftrag." })).toBeInTheDocument();
  });

  it("lists an open statement and filters by state in the address", async () => {
    seedAccepted();
    const { user, router } = renderAt("/desk/abrechnung");
    const row = await screen.findByRole("row", { name: /KW 49\/2026/ });
    expect(within(row).getByText("vorläufig")).toBeInTheDocument();
    expect(within(row).getByText("38,50 €")).toBeInTheDocument();
    expect(within(row).getByText("am 11.12.2026")).toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "abgeschlossen" }));
    await waitFor(() => expect(router.state.location.search).toMatchObject({ status: "sealed" }));
    expect(await screen.findByRole("heading", { name: "Keine Abrechnung passt dazu." })).toBeInTheDocument();
  });

  it("shows a sealed statement's digest, key, due day and the sentence that it is no invoice", async () => {
    const { statementId } = seedSealed();
    renderAt(`/desk/abrechnung/${statementId}`);
    expect(await screen.findByRole("heading", { level: 1, name: "Abrechnung KW 49/2026 · Elektro Meier GmbH" })).toBeInTheDocument();
    expect(screen.getByText("Abgeschlossen am 11.12.2026: 1 Posten, 38,50 €, zahlbar bis 25.12.2026.")).toBeInTheDocument();
    expect(screen.getByText(/ist keine Rechnung und keine Gutschrift/)).toBeInTheDocument();
    expect(screen.getByText(money.statement(statementId).digest ?? "-")).toBeInTheDocument();
    expect(screen.getByText("3f2a 9c11 b7e0 4d55 a1c8 e2f6 d9b0 4a73")).toBeInTheDocument();
    expect(screen.getByText("25.12.2026")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "CSV herunterladen" })).toBeInTheDocument();
  });

  it("„Warum?“ shows the line's versions and cause", async () => {
    const { statementId, job } = seedSealed();
    const { user } = renderAt(`/desk/abrechnung/${statementId}`);
    await user.click(await screen.findByRole("link", { name: `Warum? ${job.reference}, Erledigt` }));
    const panel = await screen.findByRole("dialog", { name: "Warum 38,50 €?" });
    expect(within(panel).getByText(/Zählerwechsel Strom, Posten „Erledigt“: 1 × 38,50 € nach Rahmenvertrag/)).toBeInTheDocument();
    expect(within(panel).getByText(/^sha256:5d1c/)).toBeInTheDocument();
    expect(within(panel).getByText("2026.11.1")).toBeInTheDocument();
    expect(within(panel).getAllByText("Abgenommen am 03.12.2026.").length).toBeGreaterThan(0);
  });

  it("refuses a paid day in the future and one before the sealing, and records today", async () => {
    const { statementId } = seedSealed();
    const { user } = renderAt(`/desk/abrechnung/${statementId}?bezahlt=1`);
    const sheet = await screen.findByRole("dialog", { name: "Als bezahlt eintragen" });
    const day = within(sheet).getByLabelText("Bezahlt am") as HTMLInputElement;
    await user.clear(day);
    await user.type(day, "2027-01-30");
    await user.click(within(sheet).getByRole("button", { name: "Eintragen" }));
    expect(await within(sheet).findByText("Das Datum liegt in der Zukunft.")).toBeInTheDocument();
    await user.clear(day);
    await user.type(day, "2026-12-01");
    await user.click(within(sheet).getByRole("button", { name: "Eintragen" }));
    expect(await within(sheet).findByText("Das Datum liegt vor dem Abschluss.")).toBeInTheDocument();
    await user.clear(day);
    await user.type(day, "2026-12-11");
    await user.click(within(sheet).getByRole("button", { name: "Eintragen" }));
    expect(await screen.findByText("Als bezahlt am 11.12.2026 eingetragen.", { selector: "span" })).toBeInTheDocument();
    expect(money.statement(statementId).paid_on).toBe("2026-12-11");
  });

  it("sends an answer to the firm's objection once and shows it", async () => {
    const { statementId } = seedSealed();
    money.objectToLine(statementId, { line_key: null, reason: "missing-line", note: "PM-4999 fehlt." });
    const { user } = renderAt(`/desk/abrechnung/${statementId}`);
    await user.click(await screen.findByRole("link", { name: "Antworten: Es fehlt ein Auftrag, ganze Abrechnung" }));
    const sheet = await screen.findByRole("dialog", { name: "Antwort" });
    await user.type(within(sheet).getByRole("textbox", { name: "Antwort" }), "Kommt in KW 50.");
    await user.click(within(sheet).getByRole("button", { name: "Antwort senden" }));
    expect(await screen.findByText("Kommt in KW 50.")).toBeInTheDocument();
    expect(screen.getByText(/^Deine Antwort vom/)).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: /^Antworten/ })).not.toBeInTheDocument();
    expect(db.world.db.lineObjections[0]?.answer?.text).toBe("Kommt in KW 50.");
  });

  it("says an unknown statement does not exist", async () => {
    renderAt("/desk/abrechnung/elektro-meier-2020-w01");
    expect(await screen.findByRole("heading", { level: 1, name: "Diese Abrechnung gibt es nicht." })).toBeInTheDocument();
  });
});
