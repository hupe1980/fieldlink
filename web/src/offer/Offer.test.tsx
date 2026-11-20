import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import * as db from "../mocks/db";
import { OfferPage } from "./OfferPage";

/** The offer's own document at its address. */
function renderAt(path: string) {
  history.replaceState(null, "", path);
  return { ...render(<OfferPage />), user: userEvent.setup() };
}

async function open() {
  const { key } = db.seedOffer();
  const view = renderAt(`/a/${key}`);
  await screen.findByRole("heading", { level: 1, name: "36 Zählerwechsel" });
  return { key, ...view };
}

describe("the offer before an answer", () => {
  it("shows the Paket and nothing personal: no house number, name or meter", async () => {
    const { key } = await open();
    const page = document.body.textContent ?? "";
    expect(page).toContain("48143–48149 · bis 31.01.2027");
    expect(page.replace(/\u00a0/g, " ")).toContain("38,50 €");
    expect(page).toContain("Antwort bis Do, 26.11.2026");

    // The addresses exist; the page before a take must not carry them.
    db.take(key);
    const jobs = db.offer(key).jobs ?? [];
    expect(jobs).toHaveLength(36);
    for (const job of jobs) {
      expect(page).not.toContain(job.customer_name);
      expect(page).not.toContain(job.serial ?? "–");
      expect(page).not.toContain(`${job.street} ${job.house_number}`);
    }
    expect(page).not.toMatch(/Hausnummer|Zähler \d/);
  });

  it("keeps the two actions apart, each behind its own confirmation", async () => {
    const { key, user } = await open();
    const take = screen.getByRole("button", { name: "Paket annehmen" });
    const cannot = screen.getByRole("button", { name: "Schaffen wir nicht" });
    expect(take.parentElement).not.toContainElement(cannot);
    expect(take).toHaveClass("primary");
    expect(cannot).not.toHaveClass("primary");

    await user.click(take);
    const confirm = await screen.findByRole("alertdialog", { name: "Paket annehmen?" });
    expect(within(confirm).getByText("Ihr nehmt 36 Zählerwechsel an, fällig bis 31.01.2027.")).toBeInTheDocument();
    expect(db.offer(key).state).toBe("offered");
    await user.click(within(confirm).getByRole("button", { name: "Zurück" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(db.offer(key).state).toBe("offered");

    await user.click(screen.getByRole("button", { name: "Schaffen wir nicht" }));
    const decline = await screen.findByRole("dialog", { name: "Schaffen wir nicht" });
    expect(within(decline).getAllByRole("radio")).toHaveLength(4);
    expect(within(decline).getByText("Das hat keine Folgen für spätere Pakete.")).toBeInTheDocument();
    expect(db.offer(key).state).toBe("offered");
  });

  it("keeps the second confirmation open when the first one's closing is reported late", async () => {
    const { user } = await open();
    await user.click(screen.getByRole("button", { name: "Paket annehmen" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Paket annehmen?" });
    await user.click(within(confirm).getByRole("button", { name: "Zurück" }));
    await user.click(screen.getByRole("button", { name: "Schaffen wir nicht" }));
    await screen.findByRole("dialog", { name: "Schaffen wir nicht" });
    // A browser may deliver the first dialog's `close` after the key that opened the second.
    act(() => void confirm.dispatchEvent(new Event("close")));
    expect(screen.getByRole("dialog", { name: "Schaffen wir nicht" })).toBeInTheDocument();
  });

  it("asks for a note with „Anderes“ and declines once it has one", async () => {
    const { key, user } = await open();
    await user.click(screen.getByRole("button", { name: "Schaffen wir nicht" }));
    const decline = await screen.findByRole("dialog");
    await user.click(within(decline).getByRole("button", { name: "Absagen" }));
    expect(await within(decline).findByText("Bitte einen Grund wählen.")).toBeInTheDocument();

    await user.click(within(decline).getByRole("radio", { name: "Anderes" }));
    await user.click(within(decline).getByRole("button", { name: "Absagen" }));
    expect(await within(decline).findByText("Bitte kurz schreiben, woran es liegt.")).toBeInTheDocument();
    expect(db.offer(key).state).toBe("offered");

    await user.type(within(decline).getByRole("textbox", { name: "Was ist es?" }), "Betriebsferien");
    await user.click(within(decline).getByRole("button", { name: "Absagen" }));
    expect(await screen.findByText(/^Abgesagt am Do, 19\.11\.2026$/, { selector: "p" })).toBeInTheDocument();
    expect(db.offer(key)).toMatchObject({ state: "unplaced", reason: { code: "other" } });
    expect(screen.queryByRole("button", { name: "Paket annehmen" })).not.toBeInTheDocument();
  });

  it("takes with one confirmation and then lists the jobs by street", async () => {
    const { user } = await open();
    await user.click(screen.getByRole("button", { name: "Paket annehmen" }));
    await user.click(await screen.findByRole("button", { name: "Annehmen" }));
    const outcome = await screen.findByText("Angenommen am Do, 19.11.2026", { selector: "p" });
    await waitFor(() => expect(outcome).toHaveFocus());
    const street = screen.getByRole("region", { name: "Am Markt" });
    expect(within(street).getAllByRole("listitem")).toHaveLength(5);
    expect(within(street).getByText("A. Müller")).toBeInTheDocument();
  });
});

describe("a link that leads nowhere", () => {
  it("says so and nothing else", async () => {
    renderAt("/a/never-issued");
    expect(await screen.findByRole("heading", { level: 1, name: "Diesen Link gibt es nicht (mehr)." })).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(screen.queryAllByRole("link").filter((link) => !link.classList.contains("skip"))).toEqual([]);
  });
});
