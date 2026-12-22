import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import * as db from "../../mocks/db";
import * as money from "../../mocks/money";
import { seedWaiting } from "../../mocks/seed";
import { renderAt } from "../../test/render";

const rows = () => within(screen.getByRole("table", { name: "Aufträge, die auf Abnahme warten" })).getAllByRole("row").slice(1);

describe("Abnahme", () => {
  it("says „Nichts wartet auf Abnahme.“ when nothing waits", async () => {
    renderAt("/desk/abnahme");
    expect(await screen.findByRole("heading", { name: "Nichts wartet auf Abnahme." })).toBeInTheDocument();
  });

  it("lists the marked jobs first, each with its chip, its date and the working days left", async () => {
    const { plain, kept, sampled } = seedWaiting();
    renderAt("/desk/abnahme");
    expect(await screen.findByText("3 Aufträge warten auf Abnahme, 2 davon vorgemerkt. Ohne Einwand gelten sie an ihrem Datum als abgenommen.")).toBeInTheDocument();
    const [first, second, third] = rows();
    const marked = [first, second].map((row) => within(row as HTMLElement).getByRole("link", { name: /^PM-\d+$/ }).textContent);
    expect(marked.sort()).toEqual([kept.reference, sampled?.reference].sort());
    expect(within(first as HTMLElement).queryByText(/Foto mit Begründung|Stichprobe/)).toBeInTheDocument();
    expect(within(third as HTMLElement).getByRole("link", { name: plain.reference })).toBeInTheDocument();
    expect(within(third as HTMLElement).getByText("03.12.2026")).toBeInTheDocument();
    expect(within(third as HTMLElement).getByText("noch 11 Arbeitstage")).toBeInTheDocument();
    expect(within(third as HTMLElement).queryByText(/Foto mit Begründung|Stichprobe/)).not.toBeInTheDocument();
  });

  it("keeps only the marked ones under „Vorgemerkt“, in the address", async () => {
    seedWaiting();
    const { user, router } = renderAt("/desk/abnahme");
    await user.click(await screen.findByRole("radio", { name: /Vorgemerkt/ }));
    await waitFor(() => expect(router.state.location.search).toMatchObject({ vorgemerkt: 1 }));
    await waitFor(() => expect(rows()).toHaveLength(2));
  });

  it("accepts the selection after asking, and says how many", async () => {
    const { plain, kept } = seedWaiting();
    const { user, router } = renderAt("/desk/abnahme");
    await user.click(await screen.findByRole("checkbox", { name: `${plain.reference} auswählen` }));
    await user.click(screen.getByRole("checkbox", { name: `${kept.reference} auswählen` }));
    await waitFor(() => expect(router.state.location.search.auswahl?.split(",")).toHaveLength(2));
    expect(screen.getByText("2 ausgewählt")).toBeInTheDocument();
    await user.click(within(screen.getByRole("group", { name: "Auswahl" })).getByRole("button", { name: "Abnehmen" }));
    const confirm = await screen.findByRole("alertdialog", { name: "2 Aufträge abnehmen?" });
    expect(within(confirm).getByText("Die Aufträge gelten dann ab heute als abgenommen. Das lässt sich nicht zurücknehmen.")).toBeInTheDocument();
    // The question names what goes out: each firm's jobs by reference.
    expect(within(confirm).getByText("In die Gutschrift von")).toBeInTheDocument();
    expect(within(confirm).getByText(new RegExp(`${plain.reference}.*${kept.reference}|${kept.reference}.*${plain.reference}`))).toBeInTheDocument();
    expect(db.job(plain.id).state).toBe("submitted");
    await user.click(within(confirm).getByRole("button", { name: "Abnehmen" }));
    expect(await screen.findByText("2 Aufträge abgenommen.", { selector: "p" })).toBeInTheDocument();
    // Released money has no undo.
    expect(screen.queryByRole("button", { name: "Rückgängig" })).not.toBeInTheDocument();
    expect(db.job(plain.id).acceptance).toMatchObject({ how: { code: "person" }, accepted_on: "2026-11-19" });
    expect(db.job(kept.id).state).toBe("accepted");
  });

  it("names each job the service refused, and accepts none of the selection", async () => {
    const { plain, kept } = seedWaiting();
    const { user } = renderAt("/desk/abnahme");
    await user.click(await screen.findByRole("checkbox", { name: `${plain.reference} auswählen` }));
    await user.click(screen.getByRole("checkbox", { name: `${kept.reference} auswählen` }));
    // Meanwhile someone else accepts one of them.
    money.decide(kept.id, { decision: "accept", defects: [], note: null });
    await user.click(within(screen.getByRole("group", { name: "Auswahl" })).getByRole("button", { name: "Abnehmen" }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Abnehmen" }));
    expect(await screen.findByText(`${kept.reference}: Der Auftrag wartet nicht auf eine Abnahme.`, { selector: "li" })).toBeInTheDocument();
    expect(db.job(plain.id).state).toBe("submitted");
  });

  it("accepts one job in place with a reserved defect", async () => {
    const { plain } = seedWaiting();
    const { user } = renderAt("/desk/abnahme");
    await user.click(await screen.findByRole("link", { name: `${plain.reference} abnehmen` }));
    const dialog = await screen.findByRole("alertdialog", { name: `Auftrag ${plain.reference} abnehmen?` });
    await user.click(within(dialog).getByRole("checkbox", { name: "Zählerstand nicht plausibel" }));
    await user.click(within(dialog).getByRole("button", { name: "Unter Vorbehalt abnehmen" }));
    expect(await screen.findByText(`Auftrag ${plain.reference} abgenommen.`, { selector: "p" })).toBeInTheDocument();
    expect(db.job(plain.id).acceptance?.reserved).toEqual([{ code: "reading-implausible", label: "Zählerstand nicht plausibel" }]);
  });
});
