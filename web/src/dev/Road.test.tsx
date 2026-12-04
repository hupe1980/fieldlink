import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import * as db from "../mocks/db";
import { seedSubmitted } from "../mocks/seed";
import { renderAt } from "../test/render";
import { setRoad } from "./steps";

const step = (name: string) => (screen.getByRole("heading", { level: 2, name: new RegExp(`^${name}`) }).closest("li") as HTMLElement);

describe("the start page after the result", () => {
  it("lets the clock run to acceptance and to the sealed statement, shows each result and command line, and opens the Akte", async () => {
    const { packageId, job } = seedSubmitted();
    const reference = db.job(job.id).reference;
    setRoad({
      arrival: "arr",
      check: { ready: 37, total: 40, refused: 3 },
      imported: { created: 37, packages: 1, package: packageId },
      calledOff: { due: "2026-11-26" },
      mail: { subject: "36 Zählerwechsel", offerPath: "/a/key" },
      taken: true,
      back: { count: 36 },
      subscription: { id: "sub", delivered: true, status: 200, error: null },
      assigned: { count: 8, name: "Jonas Keller" },
      submitted: { job: job.id, reference },
      result: { type: "de.fieldlink.job.submitted", subject: reference },
    });
    const { user } = renderAt("/dev");
    await screen.findByRole("heading", { level: 2, name: /^Abnahme abwarten/ });

    await user.click(within(step("Abnahme abwarten")).getByRole("button", { name: "Uhr bis nach der Frist vorstellen" }));
    expect(await within(step("Abnahme abwarten")).findByText(`${reference} gilt seit dem 03.12.2026 als abgenommen: Die Frist lief ohne Mangel ab.`)).toBeInTheDocument();
    expect(within(step("Abnahme abwarten")).getByText(/fieldlink play --until accepted --server/)).toBeInTheDocument();

    await user.click(within(step("Abrechnung abschließen")).getByRole("button", { name: "Uhr bis nach den Prüftagen vorstellen" }));
    const sealed = step("Abrechnung abschließen");
    expect(await within(sealed).findByText("Abrechnung KW 49/2026 für Elektro Meier GmbH abgeschlossen: 1 Posten, 38,50 €, zahlbar bis 25.12.2026.")).toBeInTheDocument();
    expect(within(sealed).getByRole("link", { name: "Abrechnung ansehen" })).toHaveAttribute("href", "/desk/abrechnung/elektro-meier-2026-w49");
    expect(within(sealed).getByRole("link", { name: "Als Firma ansehen" })).toBeInTheDocument();
    expect(within(sealed).getByText(/fieldlink play --until sealed --server/)).toBeInTheDocument();

    await user.click(within(step("Akte öffnen")).getByRole("button", { name: "Akte öffnen" }));
    expect(await screen.findByRole("heading", { level: 1, name: `Akte ${reference}` })).toBeInTheDocument();
  });
});
