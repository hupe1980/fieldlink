import { screen, waitFor, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as db from "../../mocks/db";
import * as money from "../../mocks/money";
import { server } from "../../mocks/node";
import { seedFailedJob, seedFailedVisit, seedStarted, seedSubmitted, submission } from "../../mocks/seed";
import * as visit from "../../mocks/visit";
import { renderAt } from "../../test/render";

beforeEach(() => {
  // jsdom gives a fetched photo no address of its own.
  URL.createObjectURL = vi.fn(() => "blob:fieldlink/photo");
  URL.revokeObjectURL = vi.fn();
});

describe("a submitted job's page", () => {
  it("shows the visit, each capture's value, the photos' measure, who was allowed and the result", async () => {
    const { job, visit: submittedVisit } = seedSubmitted(true);
    renderAt(`/desk/auftraege/${job.id}`);
    expect(await screen.findByText("Eingereicht", { selector: ".row .status" })).toBeInTheDocument();
    const visits = screen.getByRole("region", { name: "Besuche" });
    expect(within(visits).getByRole("heading", { name: /^Besuch 1 · 19\.11\.2026, 08:00–08:00 · Elektro Meier GmbH$/ })).toBeInTheDocument();
    expect(within(visits).getByText("ausgeführt von Jonas Keller")).toBeInTheDocument();

    const evidence = within(visits).getByRole("table", { name: "Nachweis von Besuch 1" });
    expect(within(evidence).getAllByRole("row")).toHaveLength(8);
    expect(within(evidence).getByText("1.8.1: 45.210,5 kWh")).toBeInTheDocument();
    expect(within(evidence).getByText("unversehrt")).toBeInTheDocument();
    expect(within(evidence).getByText("· gescannt")).toBeInTheDocument();
    // The new meter was scanned from its label: the serial is shown, the frame behind a disclosure.
    expect(within(evidence).getByText("Gelesener Inhalt")).toBeInTheDocument();
    expect(within(evidence).getByText("Schärfe 412 (mindestens 100)")).toBeInTheDocument();
    expect(within(evidence).getByText("Schärfe 31 (mindestens 100)")).toBeInTheDocument();
    expect(within(evidence).getByText("mit Begründung behalten: Zu dunkel im Raum")).toBeInTheDocument();
    await waitFor(() => expect(within(evidence).getByRole("img", { name: "Foto des neuen Zählers" })).toHaveAttribute("src", "blob:fieldlink/photo"));

    const allowed = within(visits).getByRole("group", { name: "Darf er? Am Tag des Besuchs" });
    expect(within(allowed).getByRole("region", { name: "Darf die Firma?" })).toHaveTextContent("Ja");
    expect(within(allowed).getByRole("region", { name: "Darf er?" })).toHaveTextContent("Geprüft für den 19.11.2026");

    const result = screen.getByRole("region", { name: "Ergebnis" });
    expect(within(result).getByText("Ergebnis vom 19.11.2026 · device-change.v1")).toBeInTheDocument();
    expect(await within(result).findByText(/"shape": "device-change.v1"/)).toBeInTheDocument();
    expect(within(result).getByText(new RegExp(`^curl -s -H "Authorization: Bearer \\$TOKEN" .*/api/v1/jobs/${job.id}/results/${submittedVisit.id}$`))).toBeInTheDocument();
    expect(within(result).getByRole("button", { name: "Kopieren" })).toBeEnabled();
  });

  it("opens a photo large in a dialog and never links to it", async () => {
    const { job } = seedSubmitted();
    const { user } = renderAt(`/desk/auftraege/${job.id}`);
    await user.click(await screen.findByRole("button", { name: "Foto des alten Zählers groß zeigen" }));
    const dialog = await screen.findByRole("dialog", { name: "Foto des alten Zählers" });
    await waitFor(() => expect(within(dialog).getByRole("img", { name: "Foto des alten Zählers" })).toHaveAttribute("src", "blob:fieldlink/photo"));
    expect(document.querySelector("a[href^='blob:']")).toBeNull();
  });

  it("renders markup in a scan, a reason and a note as the text it is", async () => {
    const started = seedStarted();
    const body = submission(started.person, started.visit.id, started.job.serial ?? "", true);
    const scan = "<img src=x onerror=alert(1)>";
    const reason = "<script>alert(2)</script>";
    visit.submit(started.person, started.visit.id, {
      ...body,
      captures: {
        ...body.captures,
        "new-serial": { kind: "scan", value: scan, entered: "typed" },
        "new-photo": { kind: "photo", digest: (body.captures["new-photo"] as { digest: string }).digest, kept: { reason: "other", note: reason } },
      },
    });
    const view = renderAt(`/desk/auftraege/${started.job.id}`);
    expect(await screen.findByText(scan)).toBeInTheDocument();
    expect(screen.getByText(`mit Begründung behalten: Anderes: ${reason}`)).toBeInTheDocument();
    // The flag's sentence and the result document carry the same text.
    expect(screen.getByText(`Ein Foto wurde mit Begründung behalten: Anderes: ${reason}. Ohne Einwand gilt der Auftrag am 03.12.2026 als abgenommen.`)).toBeInTheDocument();
    expect(document.querySelector("img[src='x'], [onerror]")).toBeNull();
    expect(document.querySelectorAll("main script")).toHaveLength(0);
    view.unmount();

    db.reset();
    const again = seedStarted();
    const note = "<b>fett</b> <script>alert(3)</script>";
    visit.outcome(again.person, again.visit.id, { outcome: "aborted", reason: "other", note, photo: null });
    renderAt(`/desk/auftraege/${again.job.id}`);
    expect(await screen.findByText(note)).toBeInTheDocument();
    expect(screen.getByText("Abgebrochen — Anderes. Verantwortlich: Firma.")).toBeInTheDocument();
    expect(document.querySelector("main b, main script")).toBeNull();
  });
});

describe("a job with an open visit", () => {
  it("says since when the visit runs and names no Monteur, no assignment and no day", async () => {
    const { job } = seedStarted();
    renderAt(`/desk/auftraege/${job.id}`);
    expect(await screen.findByText("Besuch läuft seit 19.11.2026 08:00")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Besuch 1 · 19.11.2026, seit 08:00 · Elektro Meier GmbH" })).toBeInTheDocument();
    const page = document.body.textContent ?? "";
    expect(page).not.toMatch(/Jonas|Keller|zugeteilt|ausgeführt von/);
    expect(screen.queryByRole("region", { name: "Ergebnis" })).not.toBeInTheDocument();
  });
});

describe("a kept photo", () => {
  it("is a row in Eingang that „Gesehen“ on the job's page removes, and the history says so", async () => {
    const { job } = seedSubmitted(true);
    const { user } = renderAt("/desk");
    const row = (await screen.findByRole("heading", { name: /· Hauptstraße 12$/ })).closest("li") as HTMLElement;
    expect(within(row).getByText("Foto behalten")).toBeInTheDocument();
    expect(within(row).getByText("Foto mit Begründung behalten: Zu dunkel im Raum. Ohne Einwand gilt der Auftrag am 03.12.2026 als abgenommen.")).toBeInTheDocument();
    await user.click(within(row).getByRole("link", { name: "Ansehen" }));

    const flags = await screen.findByRole("region", { name: "Hinweise" });
    expect(within(flags).getByText("Ein Foto wurde mit Begründung behalten: Zu dunkel im Raum. Ohne Einwand gilt der Auftrag am 03.12.2026 als abgenommen.")).toBeInTheDocument();
    await user.click(within(flags).getByRole("button", { name: "Gesehen" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Hinweise" })).not.toBeInTheDocument());
    const notes = screen.getByRole("region", { name: "Meldungen" });
    expect(within(notes).getByText("Als gesehen vermerkt.")).toBeInTheDocument();
    // Nothing reaches the service while „Rückgängig" is offered.
    expect(db.job(job.id).flags[0]?.seen_at).toBeNull();
    await user.click(within(notes).getByRole("button", { name: "Rückgängig" }));
    expect(await within(await screen.findByRole("region", { name: "Hinweise" })).findByRole("button", { name: "Gesehen" })).toBeInTheDocument();
    await user.click(within(screen.getByRole("region", { name: "Hinweise" })).getByRole("button", { name: "Gesehen" }));
    await user.click(within(screen.getByRole("region", { name: "Meldungen" })).getByRole("button", { name: "Schließen" }));
    await waitFor(() => expect(db.job(job.id).flags[0]?.seen_at).not.toBeNull());
    expect(within(screen.getByRole("region", { name: "Verlauf" })).getByText(/^Hinweis gesehen/, { selector: "li" })).toHaveTextContent(/· von Maria Hoffmann$/);

    await user.click(screen.getAllByRole("link", { name: /^Eingang/ })[0] as HTMLElement);
    expect(await screen.findByRole("heading", { level: 1, name: "Eingang" })).toBeInTheDocument();
    expect(screen.queryByText("Foto behalten")).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: /· Hauptstraße 12$/ })).not.toBeInTheDocument();
  });
});

describe("a disputed failed visit", () => {
  it("records the customer's dispute with a note, resolves it to a party, and the history names who did both", async () => {
    const { job } = seedFailedVisit();
    const { user } = renderAt(`/desk/auftraege/${job.id}`);
    const visits = await screen.findByRole("region", { name: "Besuche" });
    expect(within(visits).getByText("Kein Zugang — Zählerraum verschlossen. Verantwortlich: Kunde.")).toBeInTheDocument();
    await user.click(within(visits).getByRole("button", { name: "Widerspruch erfassen" }));

    const sheet = await screen.findByRole("dialog", { name: "Widerspruch zu Besuch 1" });
    expect(within(sheet).getByText("Freiwillig. 0 von 500")).toBeInTheDocument();
    await user.type(within(sheet).getByLabelText("Was sagt der Kunde?"), "Ich war den ganzen Tag zu Hause.");
    expect(within(sheet).getByText("Freiwillig. 32 von 500")).toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Erfassen" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    expect(await within(visits).findByText("Strittig")).toBeInTheDocument();
    expect(within(visits).getByText("Widerspruch des Kunden vom 19.11.2026")).toBeInTheDocument();
    expect(within(visits).getByText("Ich war den ganzen Tag zu Hause.")).toBeInTheDocument();
    expect(within(visits).queryByRole("button", { name: "Widerspruch erfassen" })).not.toBeInTheDocument();
    const history = screen.getByRole("region", { name: "Verlauf" });
    expect(within(history).getByText(/^Widerspruch zum erfolglosen Besuch erfasst/, { selector: "li" })).toHaveTextContent(/· von Maria Hoffmann$/);
    // A firm's step is named by the firm.
    expect(within(history).getByText(/^Besuch 1 gescheitert/, { selector: "li" })).toHaveTextContent(/· von Elektro Meier GmbH$/);

    await user.click(within(visits).getByRole("button", { name: "Klären" }));
    const resolve = await screen.findByRole("dialog", { name: "Widerspruch zu Besuch 1 klären" });
    expect(within(resolve).getByText("Bisher verantwortlich: Kunde. Die Abrechnung folgt deiner Entscheidung.")).toBeInTheDocument();
    await user.click(within(resolve).getByRole("button", { name: "Klären" }));
    expect(within(resolve).getByText("Bitte wählen, wer verantwortlich ist.")).toBeInTheDocument();
    await user.click(within(resolve).getByRole("radio", { name: "Firma" }));
    await user.click(within(resolve).getByRole("button", { name: "Klären" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    expect(await within(visits).findByText("Geklärt: Firma am 19.11.2026")).toBeInTheDocument();
    expect(within(visits).getByText("Kein Zugang — Zählerraum verschlossen. Verantwortlich: Firma.")).toBeInTheDocument();
    expect(within(visits).queryByRole("button", { name: /Klären|Widerspruch erfassen/ })).not.toBeInTheDocument();
    expect(within(history).getByText(/^Widerspruch geklärt/, { selector: "li" })).toHaveTextContent(/· von Maria Hoffmann$/);
    expect(db.world.db.events.filter((event) => event.type === "de.fieldlink.visit.failed").map((event) => event.data.disputed ?? null)).toEqual([null, true, null]);
  });

  it("shows the refusal's sentence and keeps the dialog open", async () => {
    const { job } = seedFailedVisit();
    const detail = "Der Besuch steht schon auf einer Abrechnung. Bitte der Zeile der Abrechnung widersprechen.";
    server.use(
      http.post("*/api/v1/visits/:id/dispute", () =>
        HttpResponse.json({ type: "https://fieldlink.dev/problems/wrong-state", title: "Falscher Zustand", status: 409, detail, code: "wrong-state" }, { status: 409, headers: { "content-type": "application/problem+json" } }),
      ),
    );
    const { user } = renderAt(`/desk/auftraege/${job.id}`);
    await user.click(await screen.findByRole("button", { name: "Widerspruch erfassen" }));
    const sheet = await screen.findByRole("dialog", { name: "Widerspruch zu Besuch 1" });
    await user.click(within(sheet).getByRole("button", { name: "Erfassen" }));
    expect(await within(sheet).findByRole("alert")).toHaveTextContent(detail);
  });

  it("offers no dispute for a visit a sealed statement holds", async () => {
    const { job } = seedFailedJob();
    const line = db.job(job.id).money.lines.find((candidate) => candidate.kind === "failed-visit");
    if (line) db.setClock(money.dayStart(line.seal_on) + 5 * 60_000);
    renderAt(`/desk/auftraege/${job.id}`);
    const visits = await screen.findByRole("region", { name: "Besuche" });
    expect(within(visits).getAllByText(/^Kein Zugang/)).toHaveLength(2);
    expect(db.job(job.id).visits.every((one) => one.on_statement)).toBe(true);
    expect(within(visits).queryByRole("button", { name: "Widerspruch erfassen" })).not.toBeInTheDocument();
  });
});
