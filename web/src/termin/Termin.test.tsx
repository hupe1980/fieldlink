import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import * as db from "../mocks/db";
import * as household from "../mocks/household";
import { server } from "../mocks/node";
import { TerminPage } from "./TerminPage";

/** A placed job of the sample, perhaps with an agreed day, and its household link. */
function linked(agreed: db.Job["agreed"] = null) {
  const { key: offerKey } = db.seedOffer();
  db.take(offerKey);
  const job = db.world.db.jobs.find((candidate) => candidate.state === "placed");
  if (!job) throw new Error("no placed job");
  job.agreed = agreed;
  const key = household.makeLink(job.id, location.origin).url.split("/t/")[1] ?? "";
  return { job, key };
}

function renderAt(key: string) {
  history.replaceState(null, "", `/t/${key}`);
  return { ...render(<TerminPage />), user: userEvent.setup() };
}

describe("the household's page", () => {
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
});
