import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { world } from "../../mocks/db";
import { seedWaiting } from "../../mocks/seed";
import { renderAt } from "../../test/render";

describe("a job of requested work", () => {
  it("shows the register's request and leads to the other devices of the visit", async () => {
    const { plain } = seedWaiting();
    const job = world.db.jobs.find((candidate) => candidate.id === plain.id);
    if (!job) throw new Error("the seed has no such job");
    const line = { kind_label: "Zählerwechsel", state_label: "in Arbeit" };
    Object.assign(job, {
      document: { ...job.document, install: "Moderne Messeinrichtung" },
      work_order: {
        id: "wo-1",
        reference: "register:plan/P-7/0042",
        line: "1",
        site: "site-4711",
        cause_label: "Eichfrist endet",
        plan: "P-7",
        lot: null,
        state_label: "in Arbeit",
        lines: [
          { ...line, id: "1", job_id: job.id, serial: "1EMH0012345678" },
          { ...line, id: "2", job_id: "job-other", serial: "71234567" },
        ],
      },
    });
    renderAt(`/desk/auftraege/${job.id}`);
    const card = (await screen.findByRole("heading", { level: 2, name: "Arbeitsauftrag" })).closest("section") as HTMLElement;
    expect(within(card).getByText("register:plan/P-7/0042")).toBeInTheDocument();
    expect(within(card).getByText("Eichfrist endet")).toBeInTheDocument();
    expect(within(card).queryByText("Los")).not.toBeInTheDocument();
    expect(within(card).getByRole("heading", { level: 3, name: "2 Geräte bei diesem Besuch" })).toBeInTheDocument();
    expect(within(card).getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual(["/desk/auftraege/job-other"]);
    expect(screen.getByText("Moderne Messeinrichtung")).toBeInTheDocument();
  });

  it("is absent on any other job", async () => {
    const { plain } = seedWaiting();
    renderAt(`/desk/auftraege/${plain.id}`);
    await screen.findByRole("heading", { level: 2, name: "Angaben" });
    expect(screen.queryByRole("heading", { name: "Arbeitsauftrag" })).not.toBeInTheDocument();
  });
});
