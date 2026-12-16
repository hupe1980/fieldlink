import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import * as db from "../mocks/db";
import * as household from "../mocks/household";
import { server } from "../mocks/node";
import { TerminPage } from "./TerminPage";

type Slot = Omit<NonNullable<db.Job["agreed"]>, "basis" | "alternative" | "revision">;

/** A placed job of the sample, perhaps with an agreed day, and its household link. */
function linked(agreed: Slot | null = null) {
  const { key: offerKey } = db.seedOffer();
  db.take(offerKey);
  const job = db.world.db.jobs.find((candidate) => candidate.state === "placed");
  if (!job) throw new Error("no placed job");
  job.agreed = agreed && { ...agreed, basis: "agreed", revision: null, alternative: null };
  const key = household.makeLink(job.id, location.origin).url.split("/t/")[1] ?? "";
  return { job, key };
}

/** The job announced in writing for 15.12.2026, with an Ersatztermin on 17.12.2026 of `places` places. */
function announced(places = 1) {
  const linkedJob = linked({ on: "2026-12-15", from: null, until: null, half_day: "morning" });
  const alternative = { id: "alternative-1", day: "2026-12-17", from: "08:00", until: "10:00", half_day: null, places };
  db.world.db.alternatives = { [alternative.id]: alternative };
  Object.assign(linkedJob.job, {
    agreed: { on: "2026-12-15", from: null, until: null, half_day: "morning", basis: "notice", revision: null, alternative: { on: alternative.day, from: "08:00", until: "10:00", half_day: null } },
    alternative_id: alternative.id,
    took_alternative: false,
  });
  return linkedJob;
}

function renderAt(key: string) {
  history.replaceState(null, "", `/t/${key}`);
  return { ...render(<TerminPage />), user: userEvent.setup() };
}

describe("the household's page", () => {
  it("names the Auftraggeber as the one who agreed a client-owned window, and sends a wish to it", async () => {
    const { job, key } = linked();
    Object.assign(job, { client_owned: true, agreed: { on: "2026-12-15", from: "09:00", until: "11:00", half_day: null, basis: "client", revision: 2, alternative: null } });
    const { user } = renderAt(key);
    expect(await screen.findByRole("heading", { level: 1, name: "Dienstag, 15. Dezember 2026" })).toBeInTheDocument();
    expect(screen.getByText(`${db.AUFTRAGGEBER.name} hat diesen Termin mit Ihnen vereinbart.`)).toBeInTheDocument();
    expect(screen.getByText(new RegExp(`${db.AUFTRAGGEBER.name} ruft Sie an`))).toBeInTheDocument();
    const days = within(screen.getByRole("group", { name: "Tage, die Ihnen passen" })); // anrede: sie
    await user.click(days.getAllByRole("checkbox")[0] as HTMLElement);
    await user.click(screen.getByRole("button", { name: "Wunsch senden" }));
    await waitFor(() => expect(job.day_request).not.toBeNull());
    expect(job.agreed?.on).toBe("2026-12-15");
  });

  it("names the agreed day with its precision, the firm and whom to call, and nothing personal", async () => {
    const { job, key } = linked({ on: "2026-12-15", from: null, until: null, half_day: "morning" });
    renderAt(key);
    expect(await screen.findByRole("heading", { level: 1, name: "Dienstag, 15. Dezember 2026" })).toBeInTheDocument();
    expect(screen.getByText("Ihr Termin für Zählerwechsel")).toBeInTheDocument();
    expect(screen.getByText("vormittags", { selector: ".slot" })).toBeInTheDocument();
    expect(screen.getByText("Es kommt jemand von Elektro Meier GmbH.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "In den Kalender" })).toHaveClass("primary");
    expect(screen.getByRole("link", { name: "0800 1234 560" })).toHaveAttribute("href", "tel:08001234560");
    const page = document.body.textContent ?? "";
    for (const secret of [job.customer_name, job.street, job.serial ?? "–", job.reference]) expect(page).not.toContain(secret);
    expect(page).not.toMatch(/\d{2}:\d{2}/);
  });

  it("speaks to a household as its Auftraggeber does", async () => {
    const { key } = linked({ on: "2026-12-15", from: "08:00", until: "10:00", half_day: null });
    server.use(http.get("*/api/v1/household/:key", () => HttpResponse.json({ ...household.read(key), anrede: "du" })));
    renderAt(key);
    expect(await screen.findByText("Dein Termin für Zählerwechsel")).toBeInTheDocument();
    expect(screen.getByText("08:00 bis 10:00 Uhr")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 2, name: "Passt dir der Tag nicht?" })).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/\bSie\b|\bIhr\b/);
  });

  it("takes a wish of up to three days, says that it arrived and moves nothing", async () => {
    const { job, key } = linked({ on: "2026-12-15", from: null, until: null, half_day: "morning" });
    const { user } = renderAt(key);
    await screen.findByRole("heading", { level: 1 });
    await user.click(screen.getByRole("button", { name: "Wunsch senden" }));
    expect(await screen.findByText("Bitte wählen Sie mindestens einen Tag.")).toBeInTheDocument(); // anrede: sie
    expect(job.day_request).toBeNull();

    const days = within(screen.getByRole("group", { name: "Tage, die Ihnen passen" })).getAllByRole("checkbox"); // anrede: sie
    expect(days.length).toBe(20);
    for (const day of days.slice(0, 3)) await user.click(day);
    expect(days[3]).toBeDisabled();
    expect(screen.getByText(/Drei Tage sind gewählt/)).toBeInTheDocument();
    await user.click(days[2] as HTMLElement);
    await user.click(screen.getByRole("radio", { name: "nachmittags" }));
    await user.click(screen.getByRole("button", { name: "Wunsch senden" }));

    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Ihr Wunsch ist angekommen. Die Firma meldet sich."));
    const stored = db.world.db.jobs.find((candidate) => candidate.id === job.id);
    expect(stored?.day_request?.days).toHaveLength(2);
    expect(stored?.day_request?.half_day).toBe("afternoon");
    expect(stored?.agreed?.on).toBe("2026-12-15");
    expect(screen.getByText(/^Ihr Wunsch vom 19\.11\.2026: .*, nachmittags$/)).toBeInTheDocument();
  });

  it("without an agreed day names the period and asks which days suit", async () => {
    const { key } = linked();
    renderAt(key);
    expect(await screen.findByRole("heading", { level: 1, name: "Noch kein Termin für Zählerwechsel" })).toBeInTheDocument();
    expect(screen.getByText("Elektro Meier GmbH meldet sich bei Ihnen und vereinbart einen Tag.")).toBeInTheDocument(); // anrede: sie
    expect(screen.getByText(/^Die Arbeit ist bis \d{2}\.\d{2}\.\d{4} geplant\.$/)).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 2, name: "Welche Tage passen Ihnen?" })).toBeInTheDocument(); // anrede: sie
    expect(screen.queryByRole("button", { name: "In den Kalender" })).not.toBeInTheDocument();
  });

  it("says once that a replaced link no longer works", async () => {
    const { job, key } = linked();
    household.makeLink(job.id, location.origin);
    renderAt(key);
    expect(await screen.findByRole("heading", { level: 1, name: "Dieser Link gilt nicht mehr." })).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("lets a household take the Ersatztermin by keyboard alone, and moves only its own day", async () => {
    const { job, key } = announced(3);
    const { user } = renderAt(key);
    expect(await screen.findByRole("heading", { level: 1, name: "Dienstag, 15. Dezember 2026" })).toBeInTheDocument();
    expect(screen.getByText("Der Termin wurde Ihnen schriftlich angekündigt.")).toBeInTheDocument(); // anrede: sie
    const card = screen.getByRole("region", { name: "Ersatztermin" });
    expect(within(card).getByText("Donnerstag, 17. Dezember 2026, 08:00 bis 10:00 Uhr")).toBeInTheDocument();
    expect(within(card).getByText("Wählbar bis 14.12.2026, solange er frei ist.")).toBeInTheDocument();
    // How many places there are is the firm's business, not the street's.
    expect(card.textContent).not.toMatch(/Plätze|\b3\b/);

    const button = within(card).getByRole("button", { name: "Ersatztermin nehmen" });
    button.focus();
    await user.keyboard("{Enter}");
    const heading = await screen.findByRole("heading", { level: 1, name: "Donnerstag, 17. Dezember 2026" });
    await waitFor(() => expect(heading).toHaveFocus());
    expect(screen.getByRole("status")).toHaveTextContent("Ihr Termin ist jetzt am Donnerstag, 17. Dezember 2026.");
    expect(screen.getByText("Sie haben den Ersatztermin genommen.")).toBeInTheDocument(); // anrede: sie
    expect(screen.queryByRole("region", { name: "Ersatztermin" })).not.toBeInTheDocument();
    expect(job.agreed).toMatchObject({ on: "2026-12-17", from: "08:00", until: "10:00", basis: "agreed", alternative: null });
    const scheduled = db.world.db.events.filter((event) => event.type === "de.fieldlink.visit.scheduled");
    expect(scheduled).toHaveLength(1);
    expect(scheduled[0]?.data).toMatchObject({ on: { date: "2026-12-17" }, extensions: { "de.fieldlink": { basis: "agreed" } } });
    expect(job.history.at(-1)?.cause).toBe("alternative-taken");
  });

  it("says the Ersatztermin is gone when another household took the last place, and keeps the day", async () => {
    const { job, key } = announced(1);
    const { user } = renderAt(key);
    const card = await screen.findByRole("region", { name: "Ersatztermin" });
    const other = db.world.db.jobs.find((candidate) => candidate.state === "placed" && candidate.id !== job.id);
    if (!other) throw new Error("no second job");
    Object.assign(other, { alternative_id: "alternative-1", took_alternative: true });
    await user.click(within(card).getByRole("button", { name: "Ersatztermin nehmen" }));
    expect(await within(card).findByRole("alert")).toHaveTextContent("Der Ersatztermin ist inzwischen vergeben. Der angekündigte Tag bleibt; ein anderer Tag lässt sich unten wünschen.");
    expect(within(card).queryByRole("button")).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: "Dienstag, 15. Dezember 2026" })).toBeInTheDocument();
    expect(job.took_alternative).toBe(false);
    expect(screen.getByRole("button", { name: "Wunsch senden" })).toBeInTheDocument();
  });

  it("offers the Ersatztermin in the household's own Anrede", async () => {
    const { key } = announced();
    server.use(http.get("*/api/v1/household/:key", () => HttpResponse.json({ ...household.read(key), anrede: "du" })));
    renderAt(key);
    expect(await screen.findByText("Statt des angekündigten Tags kannst du diesen Termin nehmen:")).toBeInTheDocument();
    expect(screen.getByText("Der Termin wurde dir schriftlich angekündigt.")).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/\bSie\b|\bIhr\b/);
  });
});
