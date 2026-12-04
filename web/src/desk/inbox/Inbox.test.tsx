import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import * as db from "../../mocks/db";
import * as money from "../../mocks/money";
import { seedFailedJob, seedSubscription, seedTaken, seedWaiting } from "../../mocks/seed";
import * as visit from "../../mocks/visit";
import { renderAt } from "../../test/render";

const rowOf = async (title: RegExp | string) => (await screen.findByRole("heading", { level: 2, name: title })).closest("li") as HTMLElement;

describe("Eingang", () => {
  it("says „Nichts zu tun.“ when nothing needs a person", async () => {
    renderAt("/desk");
    expect(await screen.findByRole("heading", { name: "Nichts zu tun." })).toBeInTheDocument();
  });

  it("names the signed-in coordinator beside the Auftraggeber", async () => {
    renderAt("/desk");
    expect(await screen.findByText("Maria Hoffmann", { exact: false, selector: ".principal > span" })).toHaveTextContent("· angemeldet als Maria Hoffmann");
  });

  it("shows a failed job with its outcome, the responsible party and the number of visits", async () => {
    const { job } = seedFailedJob();
    const { user } = renderAt("/desk");
    const row = await rowOf(/· Hauptstraße 12$/);
    expect(within(row).getByText("Gescheitert")).toBeInTheDocument();
    expect(within(row).getByText("Gescheitert nach 2 Besuchen: Kein Zugang. Verantwortlich: Kunde.")).toBeInTheDocument();
    await user.click(within(row).getByRole("link", { name: "Ansehen" }));
    expect(await screen.findByText("Der Auftrag ist gescheitert: Kein Zugang.")).toBeInTheDocument();
    expect(screen.getByText("Kein Zugang — Zutritt verweigert. Verantwortlich: Kunde.")).toBeInTheDocument();
    expect(db.job(job.id).state).toBe("failed");
  });

  it("leads from a paused subscription to its delivery log", async () => {
    const { subscription } = seedSubscription(true);
    seedTaken();
    for (let day = 0; day < 4; day += 1) db.advance(1, 0);
    const { user } = renderAt("/desk");
    const row = await rowOf("Abo ‚Testempfänger‘ angehalten");
    expect(within(row).getByText("Abo angehalten")).toBeInTheDocument();
    await user.click(within(row).getByRole("link", { name: "Zustellprotokoll zeigen" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Testempfänger" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Zustellprotokoll" })).toBeInTheDocument();
    expect(subscription.id).toBeTruthy();
  });

  it("sends the workspace link again where its e-mail was not delivered", async () => {
    seedTaken();
    visit.failFirmLink();
    const { user } = renderAt("/desk");
    const row = await rowOf("Link an Elektro Meier GmbH nicht zugestellt");
    expect(within(row).getByText("Die E-Mail mit dem Arbeitsbereich-Link konnte nicht gesendet werden.")).toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Erneut senden" }));
    const ask = await screen.findByRole("alertdialog", { name: "Neuen Link an Elektro Meier GmbH senden?" });
    expect(within(ask).getByText("Der alte Link von Elektro Meier GmbH gilt dann nicht mehr, und auch die Links ihrer Monteure enden: Die Firma muss ihnen neue geben.")).toBeInTheDocument();
    await user.click(within(ask).getByRole("button", { name: "Senden" }));
    const result = await screen.findByText("Der Link ist unterwegs. Er gilt bis 17.02.2027. Die Links der Monteure gelten nicht mehr: Die Firma gibt ihnen neue.", { selector: "span" });
    await waitFor(() => expect(result.closest("p")).toHaveFocus());
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Link an Elektro Meier GmbH nicht zugestellt" })).not.toBeInTheDocument());
    expect(db.world.db.firmLink).not.toBeNull();
  });
});

describe("Eingang's rows of acceptance and statements", () => {
  it("„Zurück“ on the question before a new firm link sends nothing", async () => {
    seedTaken();
    visit.failFirmLink();
    const { user } = renderAt("/desk");
    const row = await rowOf("Link an Elektro Meier GmbH nicht zugestellt");
    const mails = db.world.db.mail.length;
    await user.click(within(row).getByRole("button", { name: "Erneut senden" }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Zurück" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(db.world.db.firmLink).toBeNull();
    expect(db.world.db.mail.length).toBe(mails);
  });

  it("shows the sample and the kept photo with their date, a second return, and leads to the job", async () => {
    const { kept, sampled, plain } = seedWaiting();
    money.decide(plain.id, { decision: "object", defects: ["serial-mismatch"], note: null });
    const { user } = renderAt("/desk");
    const sample = await rowOf(`${sampled?.reference} · Hauptstraße 12`);
    expect(within(sample).getByText("Stichprobe")).toBeInTheDocument();
    expect(within(sample).getByText("Stichprobe: Bitte ansehen. Ohne Einwand gilt der Auftrag am 03.12.2026 als abgenommen.")).toBeInTheDocument();
    const photo = (await screen.findAllByRole("heading", { level: 2 })).find((heading) => heading.textContent?.startsWith(kept.reference))?.closest("li") as HTMLElement;
    expect(within(photo).getByText(/Ohne Einwand gilt der Auftrag am 03\.12\.2026 als abgenommen\.$/)).toBeInTheDocument();
    await user.click(within(sample).getByRole("link", { name: "Ansehen" }));
    expect(await screen.findByRole("heading", { level: 1, name: `Auftrag ${sampled?.reference}` })).toBeInTheDocument();
  });

  it("names a firm's objection to a statement and leads to the statement", async () => {
    const { seedSealed } = await import("../../mocks/seed");
    const { statementId } = seedSealed();
    money.objectToLine(statementId, { line_key: null, reason: "missing-line", note: "PM-4999 fehlt." });
    const { user } = renderAt("/desk");
    const row = await rowOf("Widerspruch von Elektro Meier GmbH · KW 49/2026");
    expect(within(row).getByText("Es fehlt ein Auftrag.")).toBeInTheDocument();
    await user.click(within(row).getByRole("link", { name: "Ansehen" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Abrechnung KW 49/2026 · Elektro Meier GmbH" })).toBeInTheDocument();
  });
});

describe("a taken Paket", () => {
  it("offers a new workspace link behind a confirmation that says the old one ends", async () => {
    const { packageId, firmKey } = seedTaken();
    const { user } = renderAt(`/desk/pakete/${packageId}`);
    await user.click(await screen.findByRole("button", { name: "Arbeitsbereich-Link neu senden" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Arbeitsbereich-Link neu senden?" });
    expect(within(confirm).getByText("Der alte Link von Elektro Meier GmbH gilt dann nicht mehr, und auch die Links ihrer Monteure enden: Die Firma muss ihnen neue geben.")).toBeInTheDocument();
    expect(db.world.db.firmLink?.key).toBe(firmKey);
    await user.click(within(confirm).getByRole("button", { name: "Neu senden" }));
    expect(await screen.findByText("Der neue Link ist unterwegs. Er gilt bis 17.02.2027.", { selector: "p" })).toBeInTheDocument();
    expect(db.world.db.firmLink?.key).not.toBe(firmKey);
  });
});

describe("Aufträge", () => {
  it("filters by „Eingereicht“ and „Gescheitert“ in the address, and has no column for a person", async () => {
    seedFailedJob();
    const { user, router } = renderAt("/desk/auftraege");
    const filters = await screen.findByRole("radiogroup", { name: "Nach Status filtern" });
    await user.click(within(filters).getByRole("radio", { name: "Gescheitert" }));
    await waitFor(() => expect(router.state.location.search).toMatchObject({ state: "failed" }));
    expect(await screen.findByText("1 Auftrag", { selector: "p" })).toBeInTheDocument();
    expect(within(filters).getByRole("radio", { name: "Eingereicht" })).toBeInTheDocument();
    expect(screen.getAllByRole("columnheader").map((header) => header.textContent)).toEqual(["Auftragsnummer", "Adresse", "Kunde", "Zählernummer", "Fällig", "Status", "Firma"]);
  });
});
