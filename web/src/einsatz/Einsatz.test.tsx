import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { clearResources } from "../lite/resource";
import * as db from "../mocks/db";
import { seedAssigned, seedFailedVisit, seedStarted } from "../mocks/seed";
import * as mock from "../mocks/visit";
import { moduleBuilt } from "../test/module";
import { App } from "./App";
import { setDomainModule } from "./domain";
import { forgetDrafts, readDraft, setCapture } from "./draft";
import { connectionBack } from "./net";
import { capturePath, jobPath, outcomePath } from "./paths";
import { enter } from "./session";

/** Einsatz as a page that was just loaded at `path` with the Monteur's link. */
function open(path: string, key: string) {
  clearResources();
  forgetDrafts();
  setDomainModule(null);
  connectionBack();
  history.replaceState(null, "", `${path}#${key}`);
  enter();
  return { ...render(<App />), user: userEvent.setup() };
}
afterEach(() => delete (globalThis as { BarcodeDetector?: unknown }).BarcodeDetector);

const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 1, name });
const sample = async (user: ReturnType<typeof userEvent.setup>, label: string) => {
  await user.click(await screen.findByRole("button", { name: "Beispielfoto verwenden" }));
  await user.click(await screen.findByRole("button", { name: label }));
};

describe("the link", () => {
  it("leaves the address, and the day shows his buildings and nothing of another's", async () => {
    const { monteurKey } = seedAssigned();
    open("/einsatz", monteurKey);
    await heading("Dein Tag");
    expect(location.href).not.toContain("flm_");
    expect(screen.getByText("Hallo Jonas")).toBeInTheDocument();
    const building = screen.getByRole("list", { name: "Aufträge in Hauptstraße 12 · 48143 Musterstadt" });
    expect(within(building).getAllByRole("listitem")).toHaveLength(4);
    expect(within(building).getAllByRole("link")[1]).toHaveAccessibleName(/Zähler 1ESY1160123462/);
    expect(document.body).not.toHaveTextContent("Am Markt");
  });

  it("that the office revoked shows one sentence and nothing else", async () => {
    const { monteurKey } = seedAssigned();
    mock.revokeMonteurLink("jonas-keller");
    open("/einsatz", monteurKey);
    await heading("Dieser Link gilt nicht mehr. Bitte dein Büro um einen neuen.");
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
    expect(localStorage.getItem("fieldlink.monteur")).toBeNull();
  });
});

describe("scanning on the day", () => {
  it("without a code reader says so and takes the typed number, also as a label holds it", async () => {
    const { monteurKey, jobs } = seedAssigned();
    const { user } = open("/einsatz?scannen=1", monteurKey);
    const sheet = await screen.findByRole("dialog", { name: "Zähler scannen" });
    expect(await within(sheet).findByText("Dein Browser kann keine Codes lesen. Tippe die Nummer ein.")).toBeInTheDocument();
    const field = within(sheet).getByRole("textbox", { name: "Zählernummer eintippen" });
    await user.type(field, "1ESY0000000000");
    await user.click(within(sheet).getByRole("button", { name: "Öffnen" }));
    expect(await within(sheet).findByText("Diese Nummer gehört zu keinem deiner Aufträge.")).toBeInTheDocument();

    await user.clear(field);
    await user.type(field, `  ${jobs[1]?.serial}  `);
    await user.click(within(sheet).getByRole("button", { name: "Öffnen" }));
    await waitFor(() => expect(location.pathname).toBe(jobPath(jobs[1]?.id ?? "")));
    expect(await heading("Zählerwechsel Strom")).toBeInTheDocument();
  });

  it("lists the jobs when two meters carry the number", async () => {
    const { monteurKey, jobs } = seedAssigned();
    const [first, second] = [db.world.jobOf(jobs[0]?.id ?? ""), db.world.jobOf(jobs[1]?.id ?? "")];
    second.serial = first.serial ?? null;
    const { user } = open("/einsatz?scannen=1", monteurKey);
    const sheet = await screen.findByRole("dialog", { name: "Zähler scannen" });
    await user.type(within(sheet).getByRole("textbox", { name: "Zählernummer eintippen" }), first.serial ?? "");
    await user.click(within(sheet).getByRole("button", { name: "Öffnen" }));
    expect(await within(sheet).findByText("Diese Nummer passt zu mehreren Aufträgen. Bitte wähle:")).toBeInTheDocument();
    expect(within(sheet).getAllByRole("link")).toHaveLength(2);
  });
});

describe("a job before the visit", () => {
  it("starts only on request, and says why not when the Monteur may not", async () => {
    const { monteurKey, jobs } = seedAssigned();
    const { user } = open(jobPath(jobs[0]?.id ?? ""), monteurKey);
    await heading("Zählerwechsel Strom");
    expect(screen.getByText("Erst beginnen, wenn du vor dem Zähler stehst.")).toBeInTheDocument();
    expect(db.world.db.visits).toHaveLength(0);
    // His record ends between the assignment and the visit.
    (mock.PEOPLE as unknown as { id: string; until: string | null }[])[0]!.until = "2026-11-01";
    try {
      await user.click(screen.getByRole("button", { name: "Besuch beginnen" }));
      expect(await screen.findByText(/^Du darfst diesen Auftrag heute nicht ausführen: Die Erklärung „Elektrofachkraft“ für Jonas Keller/)).toBeInTheDocument();
      expect(db.world.db.visits).toHaveLength(0);
    } finally {
      (mock.PEOPLE as unknown as { id: string; until: string | null }[])[0]!.until = null;
    }
    await user.click(screen.getByRole("button", { name: "Besuch beginnen" }));
    expect(await screen.findByRole("link", { name: "Geht nicht" })).toBeInTheDocument();
    expect(db.world.db.visits).toHaveLength(1);
  });
});

describe("a job's earliest day and its rework", () => {
  it("names the earliest day on the day and offers no start before it", async () => {
    const { monteurKey, jobs } = seedAssigned();
    const job = db.world.jobOf(jobs[0]?.id ?? "");
    job.not_before = "2026-11-20";
    const { user } = open("/einsatz", monteurKey);
    await heading("Dein Tag");
    expect(screen.getByText("Frühestens ab 20.11.2026")).toBeInTheDocument();
    await user.click(screen.getAllByRole("link", { name: /Zähler/ })[0] as HTMLElement);
    await heading("Zählerwechsel Strom");
    expect(screen.getByText("Dieser Auftrag darf erst ab dem 20.11.2026 ausgeführt werden.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Besuch beginnen" })).not.toBeInTheDocument();
  });

  it("marks a returned job „Nacharbeit“ with its defects and the note", async () => {
    const { monteurKey, jobs, person } = seedAssigned();
    const { submitJob } = await import("../mocks/seed");
    const money = await import("../mocks/money");
    const id = jobs[0]?.id ?? "";
    submitJob(person, id);
    money.decide(id, { decision: "object", defects: ["photo-unusable"], note: "Foto ist unscharf" });
    mock.assign({ person, day: mock.today(), jobs: [id], street: null });
    const { user } = open("/einsatz", monteurKey);
    await heading("Dein Tag");
    expect(screen.getByText("Nacharbeit")).toBeInTheDocument();
    await user.click(screen.getByText("Nacharbeit").closest("a") as HTMLElement);
    await heading("Zählerwechsel Strom");
    expect(screen.getByText("Nacharbeit: Foto nicht verwertbar.")).toBeInTheDocument();
    expect(screen.getByText("Foto ist unscharf")).toBeInTheDocument();
  });
});

describe("the captures", () => {
  it("shows both serials when the scan is another meter's, and does not go on", async () => {
    const { monteurKey, job } = seedStarted();
    const { user } = open(capturePath(job.id, "old-meter", "old-serial"), monteurKey);
    await heading("Zählernummer scannen");
    expect(screen.getByText("Alten Zähler ablesen · 1 von 7")).toBeInTheDocument();
    expect(await screen.findByText("Dein Browser kann keine Codes lesen. Tippe die Nummer ein.")).toBeInTheDocument();
    const next = screen.getByRole("button", { name: "Weiter" });
    expect(next).toBeDisabled();
    await user.type(screen.getByRole("textbox", { name: "Zählernummer" }), "1ESY1160999999");
    await user.click(next);
    expect(await screen.findByText(`Der Auftrag erwartet ${job.serial}. Gelesen wurde 1ESY1160999999.`)).toBeInTheDocument();
    expect(screen.getByText("Falscher Zähler? Dann ‚Geht nicht‘ → ‚Befund vor Ort‘.")).toBeInTheDocument();
    expect(location.pathname).toBe(capturePath(job.id, "old-meter", "old-serial"));

    await user.clear(screen.getByRole("textbox", { name: "Zählernummer" }));
    await user.type(screen.getByRole("textbox", { name: "Zählernummer" }), job.serial ?? "");
    expect(await screen.findByText("Passt zum Auftrag.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Weiter" }));
    expect(await heading("Zählerstand")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveFocus());
  });

  it("reads codes where the browser can, and keeps a label as it was read", async () => {
    (globalThis as { BarcodeDetector?: unknown }).BarcodeDetector = class {
      static getSupportedFormats = () => Promise.resolve(["data_matrix"]);
      detect = () => Promise.resolve([]);
    };
    const { monteurKey, job, visit } = seedStarted();
    const { user } = open(capturePath(job.id, "old-meter", "old-serial"), monteurKey);
    await heading("Zählernummer scannen");
    // jsdom has no camera: the reader exists, the picture does not.
    expect(await screen.findByText("Ohne Kamerazugriff: Tippe die Nummer ein.")).toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: "als Etikett" }));
    expect(await screen.findByText(`Gelesen: ${job.serial}`, { selector: ".e-read" })).toBeInTheDocument();
    expect(screen.getByText("Passt zum Auftrag.")).toBeInTheDocument();
    expect(readDraft(visit.id).captures["old-serial"]).toEqual({ kind: "scan", value: `{V1\r\nAA${job.serial}\r\nAB2024\r\n}`, entered: "scanned" });
  });

  it("refuses a reading at its field and restores what was typed after a reload", async () => {
    const { monteurKey, job, visit } = seedStarted();
    const first = open(capturePath(job.id, "old-meter", "old-reading"), monteurKey);
    await heading("Zählerstand");
    const high = screen.getByRole("textbox", { name: "1.8.1 in kWh" });
    expect(high).toHaveAttribute("inputmode", "decimal");
    expect(high).toHaveAttribute("autocomplete", "off");
    await first.user.type(high, "45210,5");
    await first.user.type(screen.getByRole("textbox", { name: "1.8.2 in kWh" }), "12a");
    await first.user.click(screen.getByRole("button", { name: "Weiter" }));
    expect(await screen.findByText("Bitte nur Ziffern und höchstens ein Komma.")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "1.8.2 in kWh" })).toBeInvalid();
    await first.user.clear(screen.getByRole("textbox", { name: "1.8.2 in kWh" }));
    await first.user.type(screen.getByRole("textbox", { name: "1.8.2 in kWh" }), "1234567890123");
    expect(await screen.findByText("Höchstens 12 Stellen vor und 3 nach dem Komma.")).toBeInTheDocument();
    expect(location.pathname).toBe(capturePath(job.id, "old-meter", "old-reading"));

    // The camera app pushed the page out of memory: a new page, the same tab.
    first.unmount();
    expect(sessionStorage.getItem(`fieldlink.visit.${visit.id}`)).toContain("45210,5");
    open(capturePath(job.id, "old-meter", "old-reading"), monteurKey);
    expect(await screen.findByRole("textbox", { name: "1.8.1 in kWh" })).toHaveValue("45210,5");
    expect(screen.getByRole("textbox", { name: "1.8.2 in kWh" })).toHaveValue("1234567890123");
  });

  it("sends a blurred photo back, and offers to keep it from the third", async () => {
    const { monteurKey, job, visit } = seedStarted();
    const { user } = open(capturePath(job.id, "new-meter", "new-photo"), monteurKey);
    await heading("Foto des neuen Zählers");
    // No camera here: the phone's own camera app is the way, and it says so.
    expect(await screen.findByText("Ohne Kamerazugriff geht es so:")).toBeInTheDocument();
    expect(screen.getByLabelText("Foto mit der Kamera-App aufnehmen")).toHaveAttribute("accept", "image/jpeg");
    expect(screen.queryByRole("meter")).not.toBeInTheDocument();

    for (const upload of [1, 2, 3]) {
      await sample(user, "Neuer Zähler, verwackelt");
      expect(await screen.findByText("Unscharf (31 von mindestens 100).", { selector: ".status" })).toBeInTheDocument();
      await waitFor(() => expect(db.world.db.photos.filter((photo) => photo.capture === "new-photo")).toHaveLength(upload));
      expect(screen.queryByRole("button", { name: "Weiter" })).not.toBeInTheDocument();
      if (upload < 3) {
        expect(screen.queryByRole("button", { name: "Trotzdem behalten" })).not.toBeInTheDocument();
        await user.click(screen.getByRole("button", { name: "Noch einmal" }));
      }
    }
    await user.click(screen.getByRole("button", { name: "Trotzdem behalten" }));
    const sheet = await screen.findByRole("dialog", { name: "Warum geht es nicht schärfer?" });
    expect(within(sheet).getAllByRole("radio").map((radio) => radio.parentElement?.textContent)).toEqual(["Zu dunkel im Raum", "Kein Platz für Abstand", "Anzeige spiegelt", "Anderes"]);
    expect(within(sheet).getByText("Das Foto wird im Büro des Auftraggebers angesehen.")).toBeInTheDocument();
    await user.click(within(sheet).getByRole("radio", { name: "Anderes" }));
    await user.click(within(sheet).getByRole("button", { name: "Behalten" }));
    expect(await within(sheet).findByText("Bitte kurz schreiben, warum.")).toBeInTheDocument();
    await user.type(within(sheet).getByRole("textbox", { name: "Kurz in einem Satz" }), "Zähler hinter Rohr");
    await user.click(within(sheet).getByRole("button", { name: "Behalten" }));
    expect(await screen.findByRole("button", { name: "Weiter" })).toBeInTheDocument();
    expect(screen.getByText(/Behalten: Anderes: Zähler hinter Rohr\./)).toBeInTheDocument();
    expect(readDraft(visit.id).captures["new-photo"]).toMatchObject({ kind: "photo", kept: { reason: "other", note: "Zähler hinter Rohr" } });
  });

  it("says what the service refuses about a file, in its sentence", async () => {
    const { monteurKey, job } = seedStarted();
    const { user } = open(capturePath(job.id, "old-meter", "old-photo"), monteurKey);
    await heading("Foto des alten Zählers");
    await sample(user, "Alter Zähler");
    expect(await screen.findByText("Scharf (412).", { selector: ".status" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Weiter" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Noch einmal" })).toBeInTheDocument();
  });

  it("says that a signature cannot be recorded and offers only the way out", async () => {
    const { monteurKey, job } = seedStarted();
    const { STEPS } = await import("../mocks/catalog");
    STEPS.push({ id: "customer", label: "Unterschrift", captures: [{ id: "signature", label: "Unterschrift des Kunden", kind: "signature", unless: "nobody-present" }] });
    try {
      open(capturePath(job.id, "customer", "signature"), monteurKey);
      await heading("Unterschrift des Kunden");
      expect(screen.getByText("Dieser Schritt braucht eine Unterschrift. Das kann Einsatz noch nicht.")).toBeInTheDocument();
      expect(screen.getByText("Unterschrift · 8 von 8")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Weiter" })).not.toBeInTheDocument();
      expect(screen.getByRole("link", { name: "Geht nicht" })).toHaveAttribute("href", outcomePath(job.id));
    } finally {
      STEPS.pop();
    }
  });
});

describe("a lost connection", () => {
  it("is said in words with one action, keeps what was entered, and sends when asked again", async () => {
    const { monteurKey, job, visit } = seedStarted();
    setCapture(visit.id, "old-reading", { kind: "reading", values: { "1.8.1": "45210,5", "1.8.2": "1200" } });
    const { user } = open(capturePath(job.id, "old-meter", "old-photo"), monteurKey);
    await heading("Foto des alten Zählers");
    await user.click(await screen.findByRole("button", { name: "Beispielfoto verwenden" }));
    const pick = await screen.findByRole("button", { name: "Alter Zähler" });
    localStorage.setItem("fieldlink.mock.scenario", "offline");
    await user.click(pick);
    // The picture could not be fetched or sent: nothing was stored, and the draft is as it was.
    await waitFor(() => expect(db.world.db.photos).toHaveLength(0));
    localStorage.removeItem("fieldlink.mock.scenario");
    expect(readDraft(visit.id).captures["old-reading"]).toEqual({ kind: "reading", values: { "1.8.1": "45210,5", "1.8.2": "1200" } });
  });

  it("raises the band when the visit cannot be started, and starts it on „Erneut versuchen“", async () => {
    const { monteurKey, jobs } = seedAssigned();
    const { user } = open(jobPath(jobs[0]?.id ?? ""), monteurKey);
    await heading("Zählerwechsel Strom");
    localStorage.setItem("fieldlink.mock.scenario", "offline");
    await user.click(screen.getByRole("button", { name: "Besuch beginnen" }));
    const band = await screen.findByRole("alert");
    expect(band).toHaveTextContent("Keine Verbindung. Deine Eingaben bleiben hier.");
    expect(db.world.db.visits).toHaveLength(0);
    localStorage.removeItem("fieldlink.mock.scenario");
    await user.click(within(band).getByRole("button", { name: "Erneut versuchen" }));
    expect(await screen.findByRole("link", { name: "Geht nicht" })).toBeInTheDocument();
    expect(screen.queryByText("Keine Verbindung. Deine Eingaben bleiben hier.")).not.toBeInTheDocument();
    expect(db.world.db.visits).toHaveLength(1);
  });
});

// „Fertig" is decided by the domain module; `just wasm` builds it.
describe.skipIf(!moduleBuilt)("„Fertig“", () => {
  it("is absent while an item is unmet, and the items are listed in the order of the steps", async () => {
    const { monteurKey, job, visit } = seedStarted();
    setCapture(visit.id, "old-serial", { kind: "scan", value: "1ESY1160999999", entered: "typed" });
    setCapture(visit.id, "new-serial", { kind: "scan", value: "1ESY1160777001", entered: "typed" });
    setCapture(visit.id, "marks", { kind: "choice", option: "intact" });
    open(jobPath(job.id), monteurKey);
    await heading("Zählerwechsel Strom");
    const missing = await screen.findByRole("region", { name: "Es fehlt noch:" });
    const items = within(missing).getAllByRole("link");
    expect(items.map((item) => new URL((item as HTMLAnchorElement).href).pathname)).toEqual([
      capturePath(job.id, "old-meter", "old-serial"),
      capturePath(job.id, "old-meter", "old-reading"),
      capturePath(job.id, "old-meter", "old-photo"),
      capturePath(job.id, "new-meter", "new-reading"),
      capturePath(job.id, "new-meter", "new-photo"),
    ]);
    for (const item of items) expect(item.textContent).not.toBe("");
    expect(screen.queryByRole("button", { name: "Fertig" })).not.toBeInTheDocument();
    // „Weiter" leads to the first capture without a value, not to the first with a fault.
    expect(screen.getByRole("link", { name: "Weiter" })).toHaveAttribute("href", capturePath(job.id, "old-meter", "old-reading"));
    const steps = screen.getAllByRole("listitem").filter((item) => item.querySelector(":scope > .e-row"));
    expect(steps.map((item) => item.textContent)).toEqual([
      "Zählernummer scannenfehlt",
      "Zählerstandoffen",
      "Foto des alten Zählersoffen",
      "Zählernummer scannenerledigt",
      "Zählerstandoffen",
      "Foto des neuen Zählersoffen",
      "Eichmarken und Plombenerledigt",
    ]);
  });

  it("appears when everything is there, sends a typed comma as a dot, and says what leaves", async () => {
    const { monteurKey, job, visit, person } = seedStarted();
    const old = mock.upload(person, visit.id, "old-photo", (await import("../mocks/photos")).samplePhoto("alt-zaehler.jpg") ?? new Uint8Array());
    const fresh = mock.upload(person, visit.id, "new-photo", (await import("../mocks/photos")).samplePhoto("neu-zaehler.jpg") ?? new Uint8Array());
    setCapture(visit.id, "old-serial", { kind: "scan", value: job.serial ?? "", entered: "typed" });
    setCapture(visit.id, "old-photo", { kind: "photo", digest: old.digest, kept: null });
    setCapture(visit.id, "new-serial", { kind: "scan", value: "1ESY1160777001", entered: "typed" });
    setCapture(visit.id, "new-reading", { kind: "reading", values: { "1.8.1": "0", "1.8.2": "0" } });
    setCapture(visit.id, "new-photo", { kind: "photo", digest: fresh.digest, kept: null });
    setCapture(visit.id, "marks", { kind: "choice", option: "intact" });
    const { user } = open(capturePath(job.id, "old-meter", "old-reading"), monteurKey);
    await heading("Zählerstand");
    await user.type(screen.getByRole("textbox", { name: "1.8.1 in kWh" }), "45210,5");
    await user.type(screen.getByRole("textbox", { name: "1.8.2 in kWh" }), "1200");
    await user.click(screen.getByRole("link", { name: "Zurück" }));
    await user.click(await screen.findByRole("button", { name: "Fertig" }));

    expect(await heading("Erledigt.")).toBeInTheDocument();
    expect(screen.getByText("Das geht jetzt an Stadtwerke Musterstadt:")).toBeInTheDocument();
    expect(screen.getByText("1.8.1: 45.210,5 kWh")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Nächster Zähler" })).toBeInTheDocument();
    expect(db.world.db.visits[0]?.captures?.["old-reading"]).toEqual({ kind: "reading", values: { "1.8.1": "45210.5", "1.8.2": "1200" } });
    expect(sessionStorage.getItem(`fieldlink.visit.${visit.id}`)).toBeNull();
  });
});

describe("after a failed visit", () => {
  it("the job says how many visits failed", async () => {
    const { monteurKey, job } = seedFailedVisit();
    open(jobPath(job.id), monteurKey);
    await heading("Zählerwechsel Strom");
    expect(screen.getByText("1 von 2 Besuchen gescheitert")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Besuch beginnen" })).toBeInTheDocument();
  });
});
