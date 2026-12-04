import { screen, waitFor, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import * as db from "../../mocks/db";
import * as money from "../../mocks/money";
import { server } from "../../mocks/node";
import { seedAssigned, seedFailedVisit, seedSealed, seedWaiting } from "../../mocks/seed";
import * as visit from "../../mocks/visit";
import { renderAt } from "../../test/render";

const answer = (question: string) => (screen.getByText(question, { selector: "dt" }).closest(".record-answer") as HTMLElement);

describe("the Akte", () => {
  it("answers „open“ for a submitted job, with the date that will answer it", async () => {
    const { plain } = seedWaiting();
    renderAt(`/desk/auftraege/${plain.id}/akte`);
    expect(await screen.findByRole("heading", { level: 1, name: `Akte ${plain.reference}` })).toBeInTheDocument();
    expect(within(answer("Durfte er?")).getByText("Ja")).toBeInTheDocument();
    expect(within(answer("Durfte er?")).getByText(/^Ja: Elektro Meier GmbH und Jonas Keller durften am 19\.11\.2026 Zählerwechsel Strom ausführen\./)).toBeInTheDocument();
    expect(within(answer("Erledigt?")).getByText("Offen")).toBeInTheDocument();
    expect(within(answer("Erledigt?")).getByText("bis 03.12.2026")).toBeInTheDocument();
    expect(within(answer("Was ist geschuldet?")).getByText(/^Noch offen: 38,50 € nach Abnahme, voraussichtlich Abrechnung KW 49, zahlbar bis 25\.12\.2026\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Akte herunterladen (ZIP)" })).toBeInTheDocument();
    expect(screen.getByText("Entwicklungsschlüssel")).toBeInTheDocument();
  });

  it("answers „yes“ three times for a sealed job and names its statement", async () => {
    const { job, statementId } = seedSealed();
    renderAt(`/desk/auftraege/${job.id}/akte`);
    await screen.findByRole("heading", { level: 1, name: `Akte ${job.reference}` });
    for (const question of ["Durfte er?", "Erledigt?", "Was ist geschuldet?"]) expect(within(answer(question)).getByText("Ja")).toBeInTheDocument();
    expect(screen.getByText("38,50 €, Abrechnung KW 49, abgeschlossen am 11.12.2026, zahlbar bis 25.12.2026.")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 3, name: "Abrechnung KW 49/2026" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Zur Abrechnung" })).toHaveAttribute("href", `/desk/abrechnung/${statementId}`);
  });

  it("answers „no“ for a failed job", async () => {
    const { seedFailedJob } = await import("../../mocks/seed");
    const { job } = seedFailedJob();
    renderAt(`/desk/auftraege/${job.id}/akte`);
    await screen.findByRole("heading", { level: 1, name: `Akte ${db.job(job.id).reference}` });
    expect(within(answer("Erledigt?")).getByText("Nein")).toBeInTheDocument();
    expect(screen.getByText("Nein: Der Auftrag ist gescheitert: Kein Zugang.")).toBeInTheDocument();
  });

  it("shows the firm no marks and no download", async () => {
    const { kept } = seedWaiting();
    localStorage.setItem("fieldlink.firm", db.world.db.firmLink?.key ?? "");
    renderAt(`/f/akte/${kept.id}`);
    expect(await screen.findByRole("heading", { level: 1, name: `Akte ${kept.reference}` })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Akte herunterladen (ZIP)" })).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Hinweise" })).not.toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/Stichprobe|Foto mit Begründung behalten/);
  });

  it("shows a disputed visit as disputed, to the Desk without its actions and to the firm without the customer's words", async () => {
    const { job, visit: failed } = seedFailedVisit();
    visit.dispute(failed.id, { note: "Ich war zu Hause." });
    const desk = renderAt(`/desk/auftraege/${job.id}/akte`);
    expect(await screen.findByText("Strittig")).toBeInTheDocument();
    expect(screen.getByText("Ich war zu Hause.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Klären" })).not.toBeInTheDocument();
    desk.unmount();

    visit.resolve(failed.id, { responsible: "nobody" });
    localStorage.setItem("fieldlink.firm", db.world.db.firmLink?.key ?? "");
    renderAt(`/f/akte/${job.id}`);
    expect(await screen.findByText("Widerspruch geklärt am 19.11.2026")).toBeInTheDocument();
    expect(screen.getByText(/Verantwortlich: niemand\.$/)).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/Ich war zu Hause/);
  });

  it("shows markup in a note, an objection and a reference as the text it is", async () => {
    const { plain } = seedWaiting();
    const markup = `<img src=x onerror=alert(1)><script>alert(2)</script>`;
    db.world.jobOf(plain.id).reference = `PM-${markup}`;
    money.decide(plain.id, { decision: "object", defects: ["other"], note: markup });
    renderAt(`/desk/auftraege/${plain.id}/akte`);
    expect(await screen.findByRole("heading", { level: 1, name: `Akte PM-${markup}` })).toBeInTheDocument();
    expect(screen.getByText(markup, { selector: "blockquote" })).toBeInTheDocument();
    expect(document.querySelector("main script, main img[src='x']")).toBeNull();
  });

  it("says a job never submitted has no Akte yet", async () => {
    const { jobs } = seedAssigned();
    renderAt(`/desk/auftraege/${jobs[0]?.id}/akte`);
    expect(await screen.findByRole("heading", { name: "Für diesen Auftrag gibt es noch keine Akte." })).toBeInTheDocument();
  });

  it("downloads the bundle and saves it under the service's file name", async () => {
    const { plain } = seedWaiting();
    const saved: string[] = [];
    const click = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function (this: HTMLAnchorElement) {
      saved.push(this.download);
    };
    URL.createObjectURL ??= () => "blob:test";
    URL.revokeObjectURL ??= () => undefined;
    try {
      const { user } = renderAt(`/desk/auftraege/${plain.id}/akte`);
      await user.click(await screen.findByRole("button", { name: "Akte herunterladen (ZIP)" }));
      await waitFor(() => expect(saved).toEqual([`akte-${plain.reference}-2026-11-19.zip`]));
    } finally {
      HTMLAnchorElement.prototype.click = click;
    }
  });

  it("says the service's sentence when it builds too many Akten at once, and offers to try again", async () => {
    const { plain } = seedWaiting();
    server.use(
      http.get("*/api/v1/jobs/:id/record/bundle", () =>
        HttpResponse.json(
          { type: "https://fieldlink.dev/problems/unavailable", title: "Nicht erreichbar", status: 503, code: "unavailable", detail: "Gerade werden schon Akten erstellt. Bitte gleich noch einmal." },
          { status: 503, headers: { "retry-after": "5" } },
        ),
      ),
    );
    const { user } = renderAt(`/desk/auftraege/${plain.id}/akte`);
    await user.click(await screen.findByRole("button", { name: "Akte herunterladen (ZIP)" }));
    expect(await screen.findByText("Gerade werden schon Akten erstellt. Bitte gleich noch einmal.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Erneut versuchen" })).toBeInTheDocument();
  });
});
