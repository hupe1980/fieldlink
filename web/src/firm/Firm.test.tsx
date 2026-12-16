import { screen, waitFor, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import * as db from "../mocks/db";
import { server } from "../mocks/node";
import { seedAssigned, seedFailedVisit, seedStarted, seedSubmitted, seedTaken } from "../mocks/seed";
import * as visit from "../mocks/visit";
import { renderAt } from "../test/render";

const STREET = "/f/strasse/48143/Hauptstraße";
const enter = (key: string) => localStorage.setItem("fieldlink.firm", key);

describe("the way into the workspace", () => {
  it("takes the key from the fragment and leaves the address without it", async () => {
    const { firmKey } = seedTaken();
    history.replaceState(null, "", `/f#${firmKey}`);
    renderAt("/f");
    expect(await screen.findByRole("heading", { level: 1, name: "Eure Aufträge" })).toBeInTheDocument();
    expect(location.hash).toBe("");
    expect(localStorage.getItem("fieldlink.firm")).toBe(firmKey);
    expect(screen.getByText("Elektro Meier GmbH")).toBeInTheDocument();
    expect(screen.getByText(/Arbeitsbereich für Stadtwerke Musterstadt/)).toBeInTheDocument();
    expect(screen.getByText("Link gültig bis 17.02.2027")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Aufträge" })).toHaveAttribute("aria-current", "page");
    history.replaceState(null, "", "/");
  });

  it("says that the link is no longer valid, and nothing else, for a key the service refuses", async () => {
    seedTaken();
    enter(`flf_${"x".repeat(43)}`);
    renderAt("/f");
    expect(await screen.findByRole("heading", { level: 1, name: "Dieser Link gilt nicht mehr." })).toBeInTheDocument();
    expect(screen.queryByRole("table")).not.toBeInTheDocument();
    expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/Hauptstraße|Müller/);
    expect(localStorage.getItem("fieldlink.firm")).toBeNull();
  });

  it("names the Auftraggeber when the link ends while the workspace is open", async () => {
    const { firmKey } = seedTaken();
    enter(firmKey);
    const { router } = renderAt("/f");
    await screen.findByRole("heading", { level: 1, name: "Eure Aufträge" });
    localStorage.setItem("fieldlink.mock.scenario", "revoked-link");
    await router.navigate({ to: "/f/monteure" });
    expect(await screen.findByRole("heading", { level: 1, name: "Dieser Link gilt nicht mehr. Die Stadtwerke Musterstadt schicken euch auf Wunsch einen neuen." })).toBeInTheDocument();
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
  });

  it("asks nothing of the service without a key", async () => {
    let asked = 0;
    server.use(http.get("*/api/v1/firm", () => ((asked += 1), HttpResponse.json({}))));
    renderAt("/f/monteure");
    expect(await screen.findByRole("heading", { level: 1, name: "Dieser Link gilt nicht mehr." })).toBeInTheDocument();
    expect(asked).toBe(0);
  });
});

describe("Aufträge", () => {
  it("shows the firm's jobs by street with their counts, and no job that is not the firm's", async () => {
    const { firmKey } = seedAssigned();
    enter(firmKey);
    renderAt("/f");
    expect(await screen.findByText("28 offen · 8 zugeteilt · 0 erledigt · 0 gescheitert")).toBeInTheDocument();
    const table = await screen.findByRole("table", { name: "Straßen" });
    expect(within(table).getAllByRole("row")).toHaveLength(15);
    const row = within(table).getByRole("link", { name: "Hauptstraße" }).closest("tr") as HTMLElement;
    expect(within(row).getAllByRole("cell").map((cell) => cell.textContent)).toEqual(["48143", "Hauptstraße", "0", "8", "0", "0", "15.01.2027", ""]);
    // A street with nothing open has nothing to give out; one with open jobs has.
    expect(within(within(table).getByRole("link", { name: "Am Markt" }).closest("tr") as HTMLElement).getByRole("link", { name: "Straße zuteilen: Am Markt" })).toBeInTheDocument();
    // The sample list's job in 48231 has no firm: it is nobody's workspace's business.
    expect(db.jobs(new URLSearchParams({ q: "Dorfstraße" })).items).toHaveLength(1);
    expect(document.body.textContent).not.toMatch(/Dorfstraße|48231/);
  });

  it("says so when the firm has no jobs", async () => {
    enter(visit.devFirmKey());
    renderAt("/f");
    expect(await screen.findByRole("heading", { name: "Ihr habt gerade keine Aufträge. Neue Pakete kommen per E-Mail." })).toBeInTheDocument();
  });

  it("asks before it takes a started job away, and says that the visit was ended", async () => {
    const { firmKey, job } = seedStarted();
    enter(firmKey);
    const { user } = renderAt(STREET);
    const table = await screen.findByRole("table", { name: "Aufträge in Hauptstraße" });
    const row = within(table).getByText("begonnen").closest("tr") as HTMLElement;
    await user.click(within(row).getByRole("checkbox"));
    const selection = screen.getByRole("group", { name: "Auswahl" });
    // A started job can no longer be given to someone else, only taken away.
    expect(within(selection).getByRole("button", { name: "Zuteilen" })).toBeDisabled();
    await user.click(within(selection).getByRole("button", { name: "Zuteilung aufheben" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Zuteilung aufheben?" });
    expect(within(confirm).getByText(/^1 Auftrag ist schon begonnen\. Hebt ihr die Zuteilung auf, endet der Besuch:/)).toBeInTheDocument();
    expect(visit.openVisit(job.id)).toBeDefined();
    await user.click(within(confirm).getByRole("button", { name: "Aufheben" }));
    expect(await screen.findByText("Zuteilung von 1 Auftrag aufgehoben. 1 begonnener Besuch wurde beendet.", { selector: "#firm-result span" })).toBeInTheDocument();
    expect(visit.openVisit(job.id)).toBeUndefined();
  });

  it("counts the selection and offers its two actions; removing an assignment says what it did", async () => {
    const { firmKey, jobs } = seedAssigned();
    enter(firmKey);
    const { user } = renderAt(STREET);
    expect(await screen.findByRole("heading", { level: 1, name: "Hauptstraße, 48143" })).toBeInTheDocument();
    const table = await screen.findByRole("table", { name: "Aufträge in Hauptstraße" });
    expect(within(table).getAllByText(/^zugeteilt an Jonas Keller, Do, 19\.11\.2026$/)).toHaveLength(8);
    expect(screen.queryByRole("group", { name: "Auswahl" })).not.toBeInTheDocument();

    const boxes = within(table).getAllByRole("checkbox", { name: /auswählen$/ });
    await user.click(boxes[1] as HTMLElement);
    await user.click(boxes[2] as HTMLElement);
    const selection = screen.getByRole("group", { name: "Auswahl" });
    expect(within(selection).getByText("2 ausgewählt")).toBeInTheDocument();
    expect(within(selection).getByRole("button", { name: "Zuteilen" })).toHaveClass("primary");

    await user.click(within(selection).getByRole("button", { name: "Zuteilung aufheben" }));
    const result = await screen.findByText("Zuteilung von 2 Aufträgen aufgehoben.", { selector: "#firm-result span" });
    await waitFor(() => expect(result.closest("p")).toHaveFocus());
    expect(Object.keys(db.world.db.assignments)).toHaveLength(jobs.length - 2);
    expect(screen.queryByRole("group", { name: "Auswahl" })).not.toBeInTheDocument();
    await waitFor(() => expect(within(table).getAllByText("offen")).toHaveLength(2));

    await user.click(within(table).getByRole("checkbox", { name: "Alle auswählen" }));
    expect(screen.getByText("8 ausgewählt")).toBeInTheDocument();
  });

  it("keeps the filter in the address and takes a finished job out of the selection", async () => {
    const { firmKey } = seedSubmitted();
    enter(firmKey);
    const { user, router } = renderAt(STREET);
    const table = await screen.findByRole("table", { name: "Aufträge in Hauptstraße" });
    expect(within(table).getAllByRole("checkbox", { name: /auswählen$/ }).filter((box) => (box as HTMLInputElement).disabled)).toHaveLength(1);
    await user.click(screen.getByRole("radio", { name: "erledigt" }));
    await waitFor(() => expect(router.state.location.search).toMatchObject({ state: "done" }));
    expect(within(table).getAllByRole("row")).toHaveLength(2);
  });

  it("assigns a street to a person with a link, and says for whom and when", async () => {
    const { firmKey } = seedTaken();
    visit.createMonteurLink("jonas-keller", location.origin);
    enter(firmKey);
    const { user } = renderAt(`${STREET}?zuteilen=strasse`);
    const sheet = await screen.findByRole("dialog", { name: "8 Aufträge zuteilen" });
    expect(within(sheet).getByText("Nur ihr seht, wer was macht.")).toBeInTheDocument();
    expect(within(sheet).getByLabelText("Wann?")).toHaveValue("2026-11-20");
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await within(sheet).findByText("Bitte wählen, wer die Aufträge bekommt.")).toBeInTheDocument();

    await user.click(within(sheet).getByRole("button", { name: /Wer\?/ }));
    await user.click(await screen.findByRole("option", { name: "Jonas Keller · darf" }));
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await screen.findByText("8 Aufträge für Jonas Keller, Fr, 20.11.2026.", { selector: "#firm-result span" })).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(Object.values(db.world.db.assignments)).toHaveLength(8);
  });

  it("records a day agreed with the customer by keyboard alone, and refuses a broken window", async () => {
    const { firmKey } = seedTaken();
    visit.createMonteurLink("jonas-keller", location.origin);
    enter(firmKey);
    const { user } = renderAt(`${STREET}?zuteilen=strasse`);
    const sheet = await screen.findByRole("dialog", { name: "8 Aufträge zuteilen" });
    await user.click(within(sheet).getByRole("button", { name: /Wer\?/ }));
    await user.click(await screen.findByRole("option", { name: "Jonas Keller · darf" }));
    // Tab to the choice and move to the agreement with the arrow keys: no pointer needed.
    within(sheet).getByLabelText("Wann?").focus();
    await user.tab();
    const bases = within(sheet).getByRole("radiogroup", { name: "Termin" });
    expect(within(bases).getByRole("radio", { name: "Noch offen" })).toHaveFocus();
    await user.keyboard("{ArrowRight} ");
    expect(within(bases).getByRole("radio", { name: "Mit dem Kunden vereinbart" })).toBeChecked();
    expect(within(sheet).getByText(/^Der Auftraggeber erfährt den Termin/)).toBeInTheDocument();
    const slots = within(sheet).getByRole("radiogroup", { name: "Wann am Tag?" });
    expect(within(slots).getByRole("radio", { name: "Ganzer Tag" })).toBeChecked();
    expect(within(sheet).queryByLabelText("von")).not.toBeInTheDocument();
    // Arrow keys move through the choice, as in any radio group.
    await user.tab();
    await user.keyboard("{ArrowRight}{ArrowRight}{ArrowRight} ");
    expect(within(slots).getByRole("radio", { name: "Uhrzeit" })).toBeChecked();
    await user.type(within(sheet).getByLabelText("von"), "10:00");
    await user.type(within(sheet).getByLabelText("bis"), "08:00");
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await within(sheet).findByText("Bitte beide Uhrzeiten angeben, „bis“ nach „von“, oder einen halben oder ganzen Tag wählen.")).toBeInTheDocument();
    expect(Object.values(db.world.db.assignments)).toHaveLength(0);

    await user.clear(within(sheet).getByLabelText("von"));
    await user.type(within(sheet).getByLabelText("von"), "07:00");
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await screen.findByText("8 Aufträge für Jonas Keller, Fr, 20.11.2026. Der Auftraggeber kennt die Termine.", { selector: "#firm-result span" })).toBeInTheDocument();
    const agreed = db.world.db.jobs.filter((job) => job.agreed);
    expect(agreed).toHaveLength(8);
    expect(agreed[0]?.agreed).toEqual({ on: "2026-11-20", from: "07:00", until: "08:00", half_day: null, basis: "agreed", alternative: null, revision: null });
    expect(db.world.db.events.filter((event) => event.type === "de.fieldlink.visit.scheduled")).toHaveLength(8);
    const table = await screen.findByRole("table", { name: "Aufträge in Hauptstraße" });
    await waitFor(() => expect(within(table).getAllByText(/vereinbart: Fr, 20\.11\.2026, 07:00–08:00$/)).toHaveLength(8));
  });

  it("records a half day agreed with the customer and sends no times with it", async () => {
    const { firmKey } = seedTaken();
    visit.createMonteurLink("jonas-keller", location.origin);
    enter(firmKey);
    const { user } = renderAt(`${STREET}?zuteilen=strasse`);
    const sheet = await screen.findByRole("dialog", { name: "8 Aufträge zuteilen" });
    await user.click(within(sheet).getByRole("button", { name: /Wer\?/ }));
    await user.click(await screen.findByRole("option", { name: "Jonas Keller · darf" }));
    await user.click(within(sheet).getByRole("radio", { name: "Mit dem Kunden vereinbart" }));
    await user.click(within(sheet).getByRole("radio", { name: "Uhrzeit" }));
    await user.type(within(sheet).getByLabelText("von"), "10:00");
    // The half day replaces the window: its half-typed times are not sent.
    await user.click(within(sheet).getByRole("radio", { name: "Nachmittag" }));
    expect(within(sheet).queryByLabelText("von")).not.toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await screen.findByText("8 Aufträge für Jonas Keller, Fr, 20.11.2026. Der Auftraggeber kennt die Termine.", { selector: "#firm-result span" })).toBeInTheDocument();
    expect(db.world.db.jobs.find((job) => job.agreed)?.agreed).toEqual({ on: "2026-11-20", from: null, until: null, half_day: "afternoon", basis: "agreed", alternative: null, revision: null });
    const scheduled = db.world.db.events.filter((event) => event.type === "de.fieldlink.visit.scheduled");
    expect(scheduled[0]?.data).toMatchObject({ half_day: "afternoon" });
    expect(scheduled[0]?.data).not.toHaveProperty("from");
    const table = await screen.findByRole("table", { name: "Aufträge in Hauptstraße" });
    await waitFor(() => expect(within(table).getAllByText(/vereinbart: Fr, 20\.11\.2026, nachmittags$/)).toHaveLength(8));
  });

  it("announces a street in writing two weeks ahead, with an Ersatztermin of a few places", async () => {
    const { firmKey } = seedTaken();
    visit.createMonteurLink("jonas-keller", location.origin);
    enter(firmKey);
    const { user } = renderAt(`${STREET}?zuteilen=strasse`);
    const sheet = await screen.findByRole("dialog", { name: "8 Aufträge zuteilen" });
    await user.click(within(sheet).getByRole("button", { name: /Wer\?/ }));
    await user.click(await screen.findByRole("option", { name: "Jonas Keller · darf" }));
    await user.click(within(sheet).getByRole("radio", { name: "Schriftlich angekündigt" }));
    // The day moves to the first one an announcement of today may name.
    expect(within(sheet).getByLabelText("Wann?")).toHaveValue("2026-12-03");
    expect(within(sheet).getByText(/frühestens für den 03\.12\.2026/)).toBeInTheDocument();
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await within(sheet).findByText("Bitte einen Ersatztag angeben.")).toBeInTheDocument();

    await user.type(within(sheet).getByLabelText("Ersatztag"), "2026-12-03");
    await user.clear(within(sheet).getByLabelText("Plätze am Ersatztermin"));
    await user.type(within(sheet).getByLabelText("Plätze am Ersatztermin"), "2");
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await within(sheet).findByRole("alert")).toHaveTextContent("Der Ersatztermin muss ein anderer Tag sein als der angekündigte.");
    expect(Object.values(db.world.db.assignments)).toHaveLength(0);

    await user.clear(within(sheet).getByLabelText("Ersatztag"));
    await user.type(within(sheet).getByLabelText("Ersatztag"), "2026-12-07");
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    expect(await screen.findByText("8 Aufträge für Jonas Keller, Do, 03.12.2026, schriftlich angekündigt.", { selector: "#firm-result span" })).toBeInTheDocument();
    const announced = db.world.db.jobs.filter((job) => job.agreed?.basis === "notice");
    expect(announced).toHaveLength(8);
    expect(announced[0]?.agreed?.alternative).toEqual({ on: "2026-12-07", from: null, until: null, half_day: null });
    const scheduled = db.world.db.events.filter((event) => event.type === "de.fieldlink.visit.scheduled");
    expect(scheduled[0]?.data).toMatchObject({ extensions: { "de.fieldlink": { basis: "notice", alternative: { date: "2026-12-07" } } } });
  });

  it("shows the reason of a refused assignment and assigns nothing", async () => {
    const { firmKey } = seedTaken();
    visit.createMonteurLink("lea-brandt", location.origin);
    enter(firmKey);
    const { user } = renderAt(`${STREET}?zuteilen=strasse`);
    const sheet = await screen.findByRole("dialog", { name: "8 Aufträge zuteilen" });
    await user.click(within(sheet).getByRole("button", { name: /Wer\?/ }));
    await user.click(await screen.findByRole("option", { name: "Lea Brandt · darf nicht" }));
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    const alert = await within(sheet).findByRole("alert");
    expect(alert).toHaveTextContent("Lea Brandt darf Zählerwechsel am 20.11.2026 nicht ausführen: Die Erklärung „Elektrofachkraft“ für Lea Brandt gilt seit dem 31.10.2026 nicht mehr.");
    expect(alert).not.toHaveTextContent("Frühestens");
    expect(db.world.db.assignments).toEqual({});
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("shows the earliest day where waiting cures the refusal, and every fault of a job", async () => {
    const { firmKey } = seedTaken();
    visit.createMonteurLink("kemal-aydin", location.origin);
    enter(firmKey);
    let answer: Record<string, unknown> = {
      status: 409,
      code: "not-eligible",
      detail: "Kemal Aydın darf das nicht.",
      faults: [{ field: "/person", code: "nachweis-not-yet-valid", sentence: "Die Erklärung „Elektrofachkraft“ gilt erst ab dem 01.12.2026." }],
      from: "2026-12-01",
    };
    server.use(http.post("*/api/v1/firm/assignments", () => HttpResponse.json({ type: "x", title: "x", ...answer }, { status: answer.status as number })));
    const { user } = renderAt(`${STREET}?zuteilen=strasse`);
    const sheet = await screen.findByRole("dialog", { name: "8 Aufträge zuteilen" });
    await user.click(within(sheet).getByRole("button", { name: /Wer\?/ }));
    await user.click(await screen.findByRole("option", { name: "Kemal Aydın · darf" }));
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    const alert = await within(sheet).findByRole("alert");
    expect(alert).toHaveTextContent("Kemal Aydın darf Zählerwechsel am 20.11.2026 nicht ausführen: Die Erklärung „Elektrofachkraft“ gilt erst ab dem 01.12.2026.");
    expect(alert).toHaveTextContent("Frühestens ab 01.12.2026.");

    answer = {
      status: 422,
      code: "invalid-input",
      detail: "Nichts wurde zugeteilt.",
      faults: [
        { field: "/day", code: "in-the-past", sentence: "Der Tag liegt in der Vergangenheit." },
        { field: "/jobs/0", code: "before-not-before", sentence: "Der Auftrag darf erst ab 01.12.2026 ausgeführt werden." },
        { field: "/jobs/1", code: "not-open", sentence: "Dieser Auftrag ist schon begonnen oder nicht mehr offen." },
        { field: "/jobs/2", code: "not-open", sentence: "Dieser Auftrag ist schon begonnen oder nicht mehr offen." },
      ],
    };
    await user.click(within(sheet).getByRole("button", { name: "Zuteilen" }));
    await waitFor(() => expect(within(sheet).getByRole("alert")).toHaveTextContent("Der Tag liegt in der Vergangenheit."));
    expect(within(sheet).getByText("Der Auftrag darf erst ab 01.12.2026 ausgeführt werden.")).toBeInTheDocument();
    expect(within(sheet).getAllByText("Dieser Auftrag ist schon begonnen oder nicht mehr offen.")).toHaveLength(1);
    expect(db.world.db.assignments).toEqual({});
  });

  it("sends the office to Monteure when nobody has a link yet", async () => {
    const { firmKey } = seedTaken();
    enter(firmKey);
    renderAt(`${STREET}?zuteilen=strasse`);
    const sheet = await screen.findByRole("dialog", { name: "8 Aufträge zuteilen" });
    expect(await within(sheet).findByText("Noch hat niemand von euch einen Link. Erzeugt zuerst einen unter „Monteure“.")).toBeInTheDocument();
    expect(within(sheet).getByRole("link", { name: "Zu den Monteuren" })).toHaveAttribute("href", "/f/monteure");
    expect(within(sheet).queryByRole("button", { name: "Zuteilen" })).not.toBeInTheDocument();
  });

  it("opens a job's panel from the address, with what its visit recorded as text", async () => {
    const { firmKey, job } = seedSubmitted(true);
    db.world.db.visits[0] = { ...(db.world.db.visits[0] as (typeof db.world.db.visits)[number]) };
    enter(firmKey);
    const { router } = renderAt(`${STREET}?auftrag=${job.id}`);
    const panel = await screen.findByRole("dialog", { name: "Hauptstraße 12" });
    expect(await within(panel).findByText("ausgeführt von Jonas Keller")).toBeInTheDocument();
    expect(within(panel).getByText("Eingereicht")).toBeInTheDocument();
    expect(within(panel).getByText("1.8.1: 45210,5 kWh")).toBeInTheDocument();
    expect(within(panel).getByText("unversehrt")).toBeInTheDocument();
    expect(within(panel).getByText(/Schärfe 31 \(mindestens 100\) · mit Begründung behalten: Zu dunkel im Raum/)).toBeInTheDocument();
    expect(within(panel).getAllByRole("img")).toHaveLength(2);
    expect(router.state.location.search).toMatchObject({ auftrag: job.id });
  });

  it("shows a disputed visit in the job's panel as being resolved, without the customer's words", async () => {
    const { firmKey, job, visit: failed } = seedFailedVisit();
    visit.dispute(failed.id, { note: "Ich war zu Hause." });
    enter(firmKey);
    renderAt(`${STREET}?auftrag=${job.id}`);
    const panel = await screen.findByRole("dialog", { name: "Hauptstraße 12" });
    expect(await within(panel).findByText("Strittig – wird geklärt")).toBeInTheDocument();
    expect(panel.textContent).not.toMatch(/Ich war zu Hause/);
  });
});

describe("Monteure", () => {
  it("says for each person whether he may, and why not", async () => {
    const { firmKey } = seedTaken();
    enter(firmKey);
    renderAt("/f/monteure");
    expect(await screen.findByRole("heading", { level: 1, name: "Eure Monteure" })).toBeInTheDocument();
    const rows = within(await screen.findByRole("list", { name: "Monteure" })).getAllByRole("listitem");
    expect(rows.map((row) => within(row).getByRole("heading").textContent)).toEqual(["Jonas Keller", "Kemal Aydın", "Lea Brandt"]);
    expect(within(rows[0] as HTMLElement).getByText("Zählerwechsel Strom: ja")).toBeInTheDocument();
    expect(within(rows[2] as HTMLElement).getByText("Zählerwechsel Strom: nein: Die Erklärung „Elektrofachkraft“ für Lea Brandt gilt seit dem 31.10.2026 nicht mehr.")).toBeInTheDocument();
    expect(within(rows[0] as HTMLElement).getByText("kein Link")).toBeInTheDocument();
    expect(screen.getByText("Fehlt jemand? Die Stadtwerke Musterstadt tragen eure Leute mit ihren Nachweisen ein.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Monteure" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "Aufträge" })).not.toHaveAttribute("aria-current");
  });

  it("shows a new link once: after „Fertig“ it is in no document and in no storage of the page", async () => {
    const { firmKey } = seedTaken();
    enter(firmKey);
    const { user } = renderAt("/f/monteure");
    await user.click(await screen.findByRole("button", { name: "Link erzeugen für Jonas Keller" }));
    const dialog = await screen.findByRole("dialog", { name: "Link für Jonas Keller" });
    const field = within(dialog).getByRole("textbox", { name: "Adresse" });
    expect(field).toHaveAttribute("readonly");
    const url = (field as HTMLInputElement).value;
    expect(url).toMatch(/\/einsatz#flm_[A-Za-z0-9_-]{43}$/);
    expect(within(dialog).getByText("Diesen Link seht ihr nur jetzt. Wer ihn hat, sieht Jonas Kellers Aufträge. Gültig bis 19.12.2026.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Kopieren" })).toBeInTheDocument();
    // jsdom cannot share: the button is offered only where the browser can.
    expect(within(dialog).queryByRole("button", { name: "Teilen" })).not.toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Fertig" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const key = url.split("#")[1] ?? "–";
    expect(document.documentElement.outerHTML).not.toContain(key);
    // The mock mirrors its own world into localStorage; that is the service's memory, not the page's.
    const stores = [localStorage, sessionStorage].flatMap((store) => Object.keys(store).filter((name) => name !== "fieldlink.mock").map((name) => store.getItem(name)));
    expect(stores.join("\n")).not.toContain(key);
    expect(location.href).not.toContain(key);

    const row = (await screen.findByText("Link gültig bis 19.12.2026")).closest("li") as HTMLElement;
    expect(within(row).getByRole("button", { name: "Neuen Link erzeugen für Jonas Keller" })).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: "Link von Jonas Keller sperren" })).toBeInTheDocument();
  });

  it("revokes a link after a confirmation that says what follows", async () => {
    const { firmKey } = seedTaken();
    visit.createMonteurLink("jonas-keller", location.origin);
    enter(firmKey);
    const { user } = renderAt("/f/monteure");
    await user.click(await screen.findByRole("button", { name: "Link von Jonas Keller sperren" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Link von Jonas Keller sperren?" });
    expect(within(confirm).getByText("Er kann Einsatz dann nicht mehr öffnen. Ein Besuch, den er gerade begonnen hat, endet; er zählt nicht als Versuch.")).toBeInTheDocument();
    await user.click(within(confirm).getByRole("button", { name: "Zurück" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(db.world.db.people["jonas-keller"]?.state).toBe("active");

    await user.click(screen.getByRole("button", { name: "Link von Jonas Keller sperren" }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Sperren" }));
    expect(await screen.findByText("Link gesperrt")).toBeInTheDocument();
    expect(db.world.db.people["jonas-keller"]).toMatchObject({ state: "revoked", key: null });
  });
});
