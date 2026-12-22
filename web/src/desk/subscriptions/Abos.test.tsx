import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import * as db from "../../mocks/db";
import * as hooks from "../../mocks/hooks";
import { seedSubmitted, seedSubscription } from "../../mocks/seed";
import { queryClient } from "../../router";
import { renderAt } from "../../test/render";

/** Everything a secret could have been left in. */
const everywhere = () =>
  [document.documentElement.outerHTML, JSON.stringify({ ...localStorage }), JSON.stringify({ ...sessionStorage }), location.href, JSON.stringify(queryClient.getQueryCache().getAll().map((query) => query.state.data)), JSON.stringify(queryClient.getMutationCache().getAll().map((mutation) => mutation.state.data))]
    .join("\n")
    // The mock mirrors its world, secrets included, as the service's database would hold them.
    .replace(localStorage.getItem("fieldlink.mock") ?? "\u0000", "")
    .replace(JSON.stringify(localStorage.getItem("fieldlink.mock") ?? "\u0000"), "");

async function openSheet() {
  const view = renderAt("/desk/abos?neu=1");
  const sheet = await screen.findByRole("dialog", { name: "Abo anlegen" });
  return { ...view, sheet };
}

describe("creating a subscription", () => {
  it("says at the address why it is refused: no https, credentials, not public", async () => {
    const { user, sheet } = await openSheet();
    const url = within(sheet).getByRole("textbox", { name: "Adresse (https)" });
    await user.type(within(sheet).getByRole("textbox", { name: "Name" }), "Abrechnung");
    await user.click(within(sheet).getByRole("checkbox", { name: "Aufträge" }));
    for (const [address, sentence] of [
      ["http://example.org/hook", "Die Adresse muss mit https beginnen."],
      ["https://tom:geheim@example.org/hook", "Die Adresse darf keine Zugangsdaten enthalten."],
      ["https://10.0.0.5/hook", "Diese Adresse ist nicht öffentlich erreichbar. Interne Adressen trägt der Betrieb in der Konfiguration ein."],
    ] as const) {
      await user.clear(url);
      await user.type(url, address);
      await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));
      await waitFor(() => expect(url).toHaveAccessibleDescription(sentence));
      expect(url).toBeInvalid();
    }
    expect(hooks.list().items).toEqual([]);
  });

  it("offers the statements' events and keeps them with the subscription", async () => {
    const { user, sheet } = await openSheet();
    await user.type(within(sheet).getByRole("textbox", { name: "Name" }), "Buchhaltung");
    await user.type(within(sheet).getByRole("textbox", { name: "Adresse (https)" }), "https://example.org/hook");
    await user.click(within(sheet).getByRole("checkbox", { name: "Abrechnungen" }));
    await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));
    await waitFor(() => expect(hooks.list().items.map((item) => item.filters)).toEqual([[{ prefix: { type: "de.fieldlink.statement." } }]]));
  });

  it("puts several areas in one `any`, since every filter of a list must hold", async () => {
    const { user, sheet } = await openSheet();
    await user.type(within(sheet).getByRole("textbox", { name: "Name" }), "Termine");
    await user.type(within(sheet).getByRole("textbox", { name: "Adresse (https)" }), "https://example.org/hook");
    await user.click(within(sheet).getByRole("checkbox", { name: "Aufträge" }));
    await user.click(within(sheet).getByRole("checkbox", { name: "Besuche" }));
    await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));
    await waitFor(() =>
      expect(hooks.list().items.map((item) => item.filters)).toEqual([[{ any: [{ prefix: { type: "de.fieldlink.job." } }, { prefix: { type: "de.fieldlink.visit." } }] }]]),
    );
  });

  it("takes a custom filter as JSON, starting from the areas chosen, and says which filter is wrong", async () => {
    const { user, sheet } = await openSheet();
    await user.type(within(sheet).getByRole("textbox", { name: "Name" }), "Nur PM");
    await user.type(within(sheet).getByRole("textbox", { name: "Adresse (https)" }), "https://example.org/hook");
    await user.click(within(sheet).getByRole("checkbox", { name: "Aufträge" }));
    await user.click(within(sheet).getByRole("checkbox", { name: "Eigener Filter" }));
    const json = within(sheet).getByRole("textbox", { name: "Filter (JSON)" });
    expect(JSON.parse((json as HTMLTextAreaElement).value)).toEqual([{ prefix: { type: "de.fieldlink.job." } }]);
    expect(within(sheet).getByRole("checkbox", { name: "Aufträge" })).toBeDisabled();

    await user.clear(json);
    await user.type(json, "nicht json");
    await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));
    await waitFor(() => expect(json).toHaveAccessibleDescription(/Bitte eine JSON-Liste von Filtern angeben/));

    await user.clear(json);
    await user.paste('[{"prefix": {"type": "de.fieldlink.job."}}, {"sql": "subject LIKE \'PM-%\'"}]');
    await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));
    await waitFor(() => expect(json).toHaveAccessibleDescription(/Filter 2: Diesen Filter prüft nur der Dienst/));

    await user.clear(json);
    await user.paste('[{"prefix": {"type": "de.fieldlink.job."}}, {"prefix": {"subject": "PM-"}}]');
    await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));
    await waitFor(() => expect(hooks.list().items).toHaveLength(1));
    expect(hooks.list().items[0]?.filters).toEqual([{ prefix: { type: "de.fieldlink.job." } }, { prefix: { subject: "PM-" } }]);
  });

  it("asks for a name and at least one event at their fields", async () => {
    const { user, sheet } = await openSheet();
    await user.type(within(sheet).getByRole("textbox", { name: "Adresse (https)" }), "https://example.org/hook");
    await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));
    expect(await within(sheet).findByText("Bitte mindestens ein Ereignis wählen.")).toBeInTheDocument();
    expect(within(sheet).getByRole("textbox", { name: "Name" })).toHaveAccessibleDescription("Bitte einen Namen angeben.");
  });

  it("shows the secret once, and after „Fertig“ it is in no document, storage, address or cache", async () => {
    const { user, sheet, router } = await openSheet();
    await user.type(within(sheet).getByRole("textbox", { name: "Name" }), "Abrechnung");
    await user.type(within(sheet).getByRole("textbox", { name: "Adresse (https)" }), "https://example.org/hook");
    await user.click(within(sheet).getByRole("checkbox", { name: "Alle" }));
    await user.click(within(sheet).getByRole("button", { name: "Anlegen" }));

    const dialog = await screen.findByRole("alertdialog", { name: "Geheimnis" });
    const secret = (within(dialog).getByRole("textbox", { name: "Geheimnis" }) as HTMLInputElement).value;
    expect(secret).toMatch(/^whsec_.{40,}$/);
    expect(secret).toBe(db.world.db.subscriptions[0]?.secret);
    expect(within(dialog).getByText("Dieses Geheimnis siehst du nur jetzt. Der Empfänger prüft damit jede Zustellung.")).toBeInTheDocument();
    expect(router.state.location.search).toEqual({});

    // Escape does not throw the secret away.
    await user.keyboard("{Escape}");
    const done = within(dialog).getByRole("button", { name: "Fertig" });
    expect(done).toBeDisabled();
    expect(screen.getByRole("alertdialog", { name: "Geheimnis" })).toBeInTheDocument();
    expect(everywhere()).toContain(secret);

    await user.click(within(dialog).getByRole("checkbox", { name: "Ich habe es gesichert" }));
    await user.click(done);
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(everywhere()).not.toContain(secret);
    expect(everywhere()).not.toContain("whsec_");
    expect(await screen.findByRole("row", { name: "Abrechnung" })).toHaveTextContent(/example\.org.*Alle.*aktiv/);
    expect(screen.getByText("Das Abo ‚Abrechnung‘ ist angelegt.", { selector: "p" })).toBeInTheDocument();
  });
});

describe("a subscription's page", () => {
  it("sends a test event and says how it went", async () => {
    const { subscription } = seedSubscription();
    const { user } = renderAt(`/desk/abos/${subscription.id}`);
    await user.click(await screen.findByRole("button", { name: "Test senden" }));
    const result = await screen.findByText("Zugestellt (204) in 82 ms.", { selector: "p" });
    await waitFor(() => expect(result).toHaveFocus());
    expect(await screen.findByRole("row", { name: /Testereignis.*zugestellt/ })).toBeInTheDocument();
  });

  it("lists deliveries with tries, filters them in the address and sends again from a point", async () => {
    const { subscription } = seedSubscription(true);
    const world = db.world.db;
    const kept = { subscriptions: world.subscriptions, deliveries: world.deliveries, sink: world.sink };
    seedSubmittedInto(kept);
    const { user, router } = renderAt(`/desk/abos/${subscription.id}`);
    const row = await screen.findByRole("row", { name: /job\.submitted.*wartet/ });
    expect(row).toHaveTextContent("Antwort 500");
    expect(screen.getByText("Das Protokoll reicht 30 Tage zurück.")).toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: "zugestellt" }));
    await waitFor(() => expect(router.state.location.search).toEqual({ state: "delivered" }));
    expect(await screen.findByRole("heading", { name: "Keine Zustellung mit diesem Status." })).toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "zugestellt" }));

    await user.click(await screen.findByRole("row", { name: /job\.submitted/ }));
    const tries = await screen.findByRole("dialog", { name: /^Zustellung vom/ });
    expect(router.state.location.search).toMatchObject({ zustellung: expect.stringMatching(/^del-/) });
    expect(await within(tries).findByRole("table", { name: "Versuche" })).toBeInTheDocument();
    expect(within(tries).getByText("Antwort 500")).toBeInTheDocument();

    await user.click(within(tries).getByRole("button", { name: "Ab hier alle erneut senden" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Ab hier alle erneut senden?" });
    const before = db.world.db.deliveries.length;
    await user.click(within(confirm).getByRole("button", { name: "Erneut senden" }));
    // „Ab hier" includes the delivery's own event; it is the newest one.
    expect(await screen.findByText("1 Ereignis wird erneut gesendet.", { selector: "p" })).toBeInTheDocument();
    expect(db.world.db.deliveries.length).toBe(before + 1);
    expect(router.state.location.search).toEqual({});
  });

  it("renews the secret behind a confirmation, pauses with undo, and deletes with undo", async () => {
    const { subscription, secret } = seedSubscription();
    const { user, router } = renderAt(`/desk/abos/${subscription.id}`);
    await user.click(await screen.findByRole("button", { name: "Geheimnis erneuern" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Geheimnis erneuern?" });
    expect(within(confirm).getByText("Das alte Geheimnis gilt noch 24 Stunden.")).toBeInTheDocument();
    await user.click(within(confirm).getByRole("button", { name: "Erneuern" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Geheimnis" });
    const renewed = (within(dialog).getByRole("textbox", { name: "Geheimnis" }) as HTMLInputElement).value;
    expect(renewed).not.toBe(secret);
    await user.click(within(dialog).getByRole("checkbox", { name: "Ich habe es gesichert" }));
    await user.click(within(dialog).getByRole("button", { name: "Fertig" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(everywhere()).not.toContain("whsec_");

    await user.click(screen.getByRole("button", { name: "Anhalten" }));
    const notes = screen.getByRole("region", { name: "Meldungen" });
    expect(await within(notes).findByText("Das Abo ist angehalten.")).toBeInTheDocument();
    expect(screen.getByText(/^seit 19\.11\.2026: /)).toBeInTheDocument();
    await user.click(within(notes).getByRole("button", { name: "Rückgängig" }));
    expect(await screen.findByRole("button", { name: "Anhalten" })).toBeInTheDocument();
    expect(db.world.db.subscriptions.find((item) => item.id === subscription.id)?.state).toBe("active");

    // Removing shows at once; the service hears of it only when the undo window closes.
    await user.click(screen.getByRole("button", { name: "Löschen" }));
    expect(await screen.findByRole("heading", { name: "Noch kein Abo." })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/desk/abos");
    expect(db.world.db.subscriptions).toHaveLength(1);
    await user.click(within(screen.getByRole("region", { name: "Meldungen" })).getByRole("button", { name: "Rückgängig" }));
    expect(await screen.findByRole("row", { name: new RegExp(subscription.name) })).toBeInTheDocument();

    await user.click(screen.getByRole("row", { name: new RegExp(subscription.name) }));
    await user.click(await screen.findByRole("button", { name: "Löschen" }));
    await user.click(within(await screen.findByRole("region", { name: "Meldungen" })).getAllByRole("button", { name: "Schließen" })[0] as HTMLElement);
    await waitFor(() => expect(db.world.db.subscriptions).toHaveLength(0));
  });
});

/** Walk the road to a submitted job in a world that keeps the subscriptions made before. */
function seedSubmittedInto(kept: Pick<db.Db, "subscriptions" | "deliveries" | "sink">) {
  Object.assign(db.world.db, kept);
  seedSubmitted();
}
