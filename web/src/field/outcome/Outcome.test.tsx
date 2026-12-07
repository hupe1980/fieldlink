import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { clearResources } from "../../lite/resource";
import * as db from "../../mocks/db";
import { seedFailedVisit, seedStarted } from "../../mocks/seed";
import * as mock from "../../mocks/visit";
import { App } from "../App";
import { forgetDrafts } from "../draft";
import { connectionBack } from "../net";
import { jobPath, outcomePath, outcomePhotoPath } from "../paths";
import { enter } from "../session";
import { resetStore } from "../store";

beforeEach(() => resetStore(mock.monteurId("jonas-keller")));

function open(path: string, key: string) {
  clearResources();
  forgetDrafts();
  connectionBack();
  history.replaceState(null, "", `${path}#${key}`);
  enter();
  return { ...render(<App />), user: userEvent.setup() };
}
const end = () => screen.getByRole("button", { name: "Besuch so beenden" });

describe("„Geht nicht“", () => {
  it("states who is responsible from the choice, and offers nobody to choose", async () => {
    const { monteurKey, job } = seedStarted();
    const { user } = open(outcomePath(job.id), monteurKey);
    await screen.findByRole("heading", { level: 1, name: "Was ist los?" });
    expect(screen.getAllByRole("radio").map((radio) => radio.parentElement?.textContent)).toEqual(["Kein Zugang", "Niemand angetroffen", "Befund vor Ort", "Abgebrochen"]);
    expect(screen.queryByText(/^Verantwortlich:/)).not.toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: "Befund vor Ort" }));
    expect(screen.queryByText(/^Verantwortlich:/)).not.toBeInTheDocument();
    for (const [reason, party] of [["Zählerschrank nicht normgerecht", "Kunde"], ["Anlage beschädigt", "niemand"], ["Falscher Zähler vor Ort", "Auftraggeber"]] as const) {
      await user.click(screen.getByRole("radio", { name: reason }));
      expect(screen.getByText(new RegExp(`^Verantwortlich: ${party}\\.`))).toBeInTheDocument();
    }
    // A finding ends the job whatever the attempt.
    expect(screen.getByText(/Damit ist der Auftrag gescheitert und geht an den Auftraggeber zurück\.$/)).toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: "Niemand angetroffen" }));
    expect(screen.getByText("Verantwortlich: niemand. Der Auftrag bleibt bei euch; das war Besuch 1 von 2.")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Grund" })).not.toBeInTheDocument();
    // Nothing on the screen lets him pick the party.
    for (const control of screen.getAllByRole("radio")) expect(control.parentElement?.textContent).not.toMatch(/^(Kunde|Firma|Auftraggeber|niemand)$/);
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
  });

  it("can be sent only with the photo and the note the outcome asks for", async () => {
    const { monteurKey, job, visit, person } = seedStarted();
    const { user } = open(outcomePath(job.id), monteurKey);
    await screen.findByRole("heading", { level: 1, name: "Was ist los?" });
    expect(end()).toBeDisabled();

    await user.click(screen.getByRole("radio", { name: "Kein Zugang" }));
    await user.click(screen.getByRole("radio", { name: "Zählerraum verschlossen" }));
    const photo = screen.getByRole("region", { name: /^Foto/ });
    expect(within(photo).getByText("Pflicht")).toBeInTheDocument();
    expect(within(photo).getByText("Foto der Tür oder des Hindernisses")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Notiz (freiwillig)" })).toBeInTheDocument();
    expect(end()).toBeDisabled();

    // The photo has a screen of its own; what was chosen is still there afterwards.
    await user.click(within(photo).getByRole("link", { name: "Foto aufnehmen" }));
    await screen.findByRole("heading", { level: 1, name: "Foto" });
    expect(location.pathname).toBe(outcomePhotoPath(job.id));
    await user.click(await screen.findByRole("button", { name: "Beispielfoto verwenden" }));
    await user.click(await screen.findByRole("button", { name: "Verschlossene Tür" }));
    await screen.findByRole("heading", { level: 1, name: "Was ist los?" });
    expect(screen.getByRole("radio", { name: "Zählerraum verschlossen" })).toBeChecked();
    await waitFor(() => expect(end()).toBeEnabled());
    expect(db.world.db.photos.filter((stored) => stored.capture === "outcome")).toHaveLength(1);

    // „Abgebrochen" with „Anderes" needs the note; its photo is optional.
    await user.click(screen.getByRole("radio", { name: "Abgebrochen" }));
    await user.click(screen.getByRole("radio", { name: "Anderes" }));
    expect(within(screen.getByRole("region", { name: /^Foto/ })).getByText("freiwillig")).toBeInTheDocument();
    expect(end()).toBeDisabled();
    await user.type(screen.getByRole("textbox", { name: "Notiz" }), "Zähler passt nicht in den Schrank");
    expect(end()).toBeEnabled();
    expect(screen.getByText("Verantwortlich: Firma. Der Auftrag bleibt bei euch; das war Besuch 1 von 2.")).toBeInTheDocument();

    await user.click(end());
    expect(await screen.findByRole("heading", { level: 1, name: "Besuch beendet." })).toBeInTheDocument();
    expect(screen.getByText("Abgebrochen: Anderes")).toBeInTheDocument();
    expect(screen.getByText("Verantwortlich: Firma")).toBeInTheDocument();
    expect(mock.visitViews(job.id)[0]).toMatchObject({ state: "failed", note: "Zähler passt nicht in den Schrank", responsible: { code: "firm" } });
    expect(sessionStorage.getItem(`fieldlink.visit.${visit.id}`)).toBeNull();
    expect(person).toBe("jonas-keller");
  });

  it("says on the last attempt that the job goes back", async () => {
    const { monteurKey, job, person } = seedFailedVisit();
    mock.startVisit(person, job.id);
    const { user } = open(outcomePath(job.id), monteurKey);
    await screen.findByRole("heading", { level: 1, name: "Was ist los?" });
    await user.click(screen.getByRole("radio", { name: "Niemand angetroffen" }));
    expect(screen.getByText("Verantwortlich: niemand. Damit ist der Auftrag gescheitert und geht an den Auftraggeber zurück.")).toBeInTheDocument();
    await user.click(end());
    expect(await screen.findByRole("heading", { level: 1, name: "Besuch beendet." })).toBeInTheDocument();
    expect(db.job(job.id).state).toBe("failed");
  });
});

describe("„Doch nicht begonnen“", () => {
  it("asks first, then leaves the job as it was and counts nothing", async () => {
    const { monteurKey, job } = seedStarted();
    const { user } = open(jobPath(job.id), monteurKey);
    await user.click(await screen.findByRole("button", { name: "Doch nicht begonnen" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Besuch verwerfen?" });
    expect(db.world.db.visits[0]?.state).toBe("open");
    await user.click(within(confirm).getByRole("button", { name: "Verwerfen" }));
    expect(await screen.findByRole("button", { name: "Besuch beginnen" })).toBeInTheDocument();
    expect(db.world.db.visits[0]?.state).toBe("abandoned");
    expect(db.job(job.id)).toMatchObject({ state: "placed", failed_visits: 0 });
  });
});
