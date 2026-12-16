import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { seedOffer, take, world } from "../../mocks/db";
import { renderAt } from "../../test/render";

/** A job of the seed whose window the Auftraggeber agrees, with a household's wish for two days. */
function clientOwned() {
  take(seedOffer().key);
  const job = world.db.jobs.find((candidate) => candidate.state === "placed");
  if (!job) throw new Error("no placed job");
  Object.assign(job, {
    client_owned: true,
    agreed: { on: "2026-12-15", from: "09:00", until: "11:00", half_day: null, basis: "client", revision: 1, alternative: null },
    day_request: { days: ["2026-12-17", "2026-12-18"], half_day: null, created_at: "2026-12-10T09:00:00+01:00" },
  });
  return job;
}

describe("a client-owned appointment on the Desk", () => {
  it("answers the household's wish with the next revision, prefilled from the wish", async () => {
    const job = clientOwned();
    const user = userEvent.setup();
    renderAt(`/desk/auftraege/${job.id}`);
    const card = (await screen.findByRole("heading", { level: 2, name: "Termin mit dem Kunden" })).closest("section") as HTMLElement;
    expect(within(card).getByText(/Stand 1/)).toBeInTheDocument();
    expect(within(card).getByText(/Der Haushalt wünscht/)).toBeInTheDocument();
    expect(screen.queryByText(/Die Firma sieht den Wunsch/)).not.toBeInTheDocument();

    await user.click(within(card).getByRole("button", { name: "Termin bestätigen" }));
    const sheet = await screen.findByRole("dialog", { name: "Termin bestätigen" });
    expect(within(sheet).getByRole("radio", { name: /17\.12\.2026/ })).toBeChecked();
    expect(within(sheet).queryByRole("radio", { name: "Vormittags" })).not.toBeInTheDocument();
    expect(within(sheet).getByText(/Stand 2/)).toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Termin bestätigen" }));

    await waitFor(() => expect(job.agreed?.revision).toBe(2));
    expect(job.agreed).toMatchObject({ on: "2026-12-17", from: "09:00", until: "11:00", basis: "client" });
    expect(job.day_request).toBeNull();
    expect(await within(card).findByText(/Stand 2/)).toBeInTheDocument();
    expect(world.db.events.at(-1)?.data).toMatchObject({ status: "confirmed", extensions: { "de.fieldlink": { basis: "client", revision: 2 } } });
  });

  it("says when someone else confirmed meanwhile and counts on from there", async () => {
    const job = clientOwned();
    const user = userEvent.setup();
    renderAt(`/desk/auftraege/${job.id}`);
    const card = (await screen.findByRole("heading", { level: 2, name: "Termin mit dem Kunden" })).closest("section") as HTMLElement;
    await user.click(within(card).getByRole("button", { name: "Termin bestätigen" }));
    const sheet = await screen.findByRole("dialog", { name: "Termin bestätigen" });
    if (job.agreed) job.agreed = { ...job.agreed, revision: 2 };
    await user.click(within(sheet).getByRole("button", { name: "Termin bestätigen" }));
    expect(await within(sheet).findByRole("alert")).toHaveTextContent("schon Stand 2 bestätigt");
    expect(await within(sheet).findByText(/Stand 3/)).toBeInTheDocument();
  });
});
