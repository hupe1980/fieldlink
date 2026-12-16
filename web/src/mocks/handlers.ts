// MSW handlers that answer as the interface under /api/v1 is documented,
// typed from schema.d.ts. They stand in for the service in `npm run dev:mock`
// and in tests; the application itself holds none of this.
import { delay, http, HttpResponse, type JsonBodyType } from "msw";
import type * as C from "../api/contract";
import type { Schemas } from "../api/lite";
import { PROBLEM_TYPE } from "../api/problem";
import { CATALOG_FILES } from "./catalog";
import * as db from "./db";
import * as hooks from "./hooks";
import * as household from "./household";
import * as money from "./money";
import { samplePhoto } from "./photos";
import { playHooks } from "./seed";
import * as visit from "./visit";

const TITLES: Record<Schemas["ProblemCode"], string> = {
  unauthorised: "Nicht angemeldet",
  forbidden: "Nicht erlaubt",
  "not-found": "Nicht gefunden",
  "invalid-input": "Ungültige Eingabe",
  limit: "Grenze überschritten",
  "rate-limited": "Zu viele Anfragen",
  conflict: "Konflikt",
  "not-eligible": "Nicht berechtigt",
  "wrong-state": "Falscher Zustand",
  "idempotency-mismatch": "Schlüssel schon verwendet",
  "reference-mismatch": "Schlüssel passt nicht zur Referenz",
  "unsupported-file": "Datei nicht unterstützt",
  unavailable: "Nicht erreichbar",
  internal: "Interner Fehler",
  "not-complete": "Nicht vollständig",
  "already-started": "Schon begonnen",
  "address-refused": "Adresse nicht erlaubt",
  erased: "Gelöscht",
};

const problem = (refusal: db.Refusal) => problemWith(refusal, {});

const problemWith = (refusal: db.Refusal, headers: Record<string, string>) =>
  HttpResponse.json(
    {
      type: `${PROBLEM_TYPE}${refusal.code}`,
      title: TITLES[refusal.code],
      status: refusal.status,
      detail: refusal.detail,
      code: refusal.code,
      ...(refusal.faults ? { faults: refusal.faults } : {}),
      ...refusal.extra,
    } satisfies Schemas["Problem"],
    { status: refusal.status, headers: { "content-type": "application/problem+json", ...headers } },
  );

type Context = { request: Request; params: Record<string, string | readonly string[] | undefined> };
const param = (context: Context, name: string) => String(context.params[name] ?? "");
const bearer = (request: Request) => /^Bearer (.+)$/.exec(request.headers.get("authorization") ?? "")?.[1] ?? null;
const body = async <T,>(request: Request) => (await request.json()) as T;

/** Who may ask: the coordinator's token, a firm's link, a Monteur's link, or anybody. */
type Kind = "coordinator" | "firm" | "monteur" | "open";

/** Refuse what the scenario or the credential refuses; the same `401` whatever was wrong with a key. */
function admit(kind: Kind, request: Request) {
  if (db.scenario() === "production" && new URL(request.url).pathname.includes("/api/v1/dev/")) throw new db.Refusal(404, "not-found", "Das gibt es nicht.");
  if (kind === "coordinator" && bearer(request) !== db.TOKEN) throw new db.Refusal(401, "unauthorised", "Bitte melde dich an.");
  if (kind === "firm") visit.firmOf(bearer(request));
}

const guarded = async (kind: Kind, context: Context, respond: () => Response | Promise<Response>) => {
  // A lost connection answers nothing at all.
  if (db.scenario() === "offline") return HttpResponse.error();
  try {
    admit(kind, context.request);
    return await respond();
  } catch (error) {
    if (error instanceof db.Refusal) return problem(error);
    throw error;
  }
};

/** Answer with JSON, turning a refusal of the mock into a problem document. */
const answer =
  (respond: (context: Context) => JsonBodyType | Promise<JsonBodyType>, kind: Kind | boolean = "coordinator", status = 200) =>
  (context: Context) =>
    guarded(kind === true ? "open" : kind === false ? "coordinator" : kind, context, async () => HttpResponse.json(await respond(context), { status }));

/** Answer for a Monteur: the person behind the key is handed to the responder. */
const field =
  (respond: (person: string, context: Context) => JsonBodyType | Promise<JsonBodyType>, status = 200) =>
  (context: Context) =>
    guarded("monteur", context, async () => HttpResponse.json(await respond(visit.personOf(bearer(context.request)), context), { status }));

const none = (act: (context: Context) => void, kind: Kind) => (context: Context) =>
  guarded(kind, context, () => {
    act(context);
    return new HttpResponse(null, { status: 204 });
  });

/** A photo as the service sends it: a JPEG that no browser may take for anything else. */
const jpeg = (bytes: Uint8Array<ArrayBuffer>, digest: string) =>
  new HttpResponse(bytes, {
    headers: {
      "content-type": "image/jpeg",
      "x-content-type-options": "nosniff",
      "content-security-policy": "default-src 'none'; sandbox",
      "cache-control": "private, no-store",
      "content-disposition": `inline; filename="${digest.replace("sha256:", "").slice(0, 12)}.jpg"`,
    },
  });

const download = (body: string, name: string) =>
  new HttpResponse(body, { headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": `attachment; filename="${name}"` } });

const origin = (request: Request) => new URL(request.url).origin;
const query = (request: Request) => new URL(request.url).searchParams;

/** Bundles being built now; a third at once is refused, as the service's export slots do. */
let exporting = 0;
const EXPORT_SLOTS = 2;
async function bundle(jobId: string) {
  if (exporting >= EXPORT_SLOTS) {
    throw new db.Refusal(503, "unavailable", "Gerade werden schon Akten erstellt. Bitte gleich noch einmal.");
  }
  exporting += 1;
  try {
    const made = money.bundle(jobId);
    await delay(400);
    return new HttpResponse(made.bytes, {
      headers: { "content-type": "application/zip", "content-disposition": `attachment; filename="${made.name}"`, "cache-control": "no-store" },
    });
  } finally {
    exporting -= 1;
  }
}
const v1 = (path: string) => `*/api/v1${path}`;

/** How often each sample photo was fetched. */
const shots = new Map<string, number>();

export const handlers = [
  http.get(v1("/me"), answer((): Schemas["Me"] => ({ role: "coordinator", auftraggeber: db.AUFTRAGGEBER, operator: db.OPERATOR, clock: db.clock(), development: db.scenario() !== "production" }))),

  http.get(v1("/jobs"), answer(({ request }) => db.jobs(new URL(request.url).searchParams))),
  http.get(v1("/jobs/:id"), answer((context) => db.job(param(context, "id")))),
  http.get(v1("/jobs/:id/why"), answer((context) => db.why(param(context, "id")))),
  http.post(
    v1("/jobs/:id/cancel"),
    answer(async (context) => db.cancel(param(context, "id"), ((await context.request.json()) as Schemas["CancelRequest"]).reason)),
  ),
  http.put(v1("/jobs/:id/appointment"), answer(async (context) => db.stateAppointment(param(context, "id"), await body<Schemas["ClientAppointmentInput"]>(context.request)))),
  http.get(v1("/jobs/:id/result"), answer((context) => visit.result(param(context, "id")))),
  http.get(v1("/jobs/:id/results/:visit"), answer((context) => money.resultOf(param(context, "id"), param(context, "visit")))),
  http.post(v1("/jobs/:id/acceptance"), answer(async (context) => money.decide(param(context, "id"), await body<C.AcceptanceInput>(context.request)))),
  http.get(v1("/jobs/:id/record"), answer((context) => money.jobRecord(param(context, "id"), "client"))),
  http.get(v1("/jobs/:id/record/bundle"), (context) =>
    guarded("coordinator", context, async () => {
      const response = await bundle(param(context, "id")).catch((error: unknown) => {
        if (error instanceof db.Refusal && error.status === 503) return problemWith(error, { "retry-after": "5" });
        throw error;
      });
      return response;
    }),
  ),
  http.get(v1("/acceptances"), answer(({ request }) => money.acceptances(query(request)))),
  http.post(v1("/acceptances"), answer(async ({ request }) => money.acceptMany(await body(request)))),
  http.get(v1("/statements"), answer(({ request }) => money.statements(query(request)))),
  http.get(v1("/statements/:id"), answer((context) => money.statement(param(context, "id")))),
  http.get(v1("/statements/:id/lines"), answer((context) => money.statementLines(param(context, "id"), query(context.request)))),
  http.get(v1("/statements/:id/csv"), (context) =>
    guarded("coordinator", context, () => download(money.statementCsv(param(context, "id")), `abrechnung-${param(context, "id")}.csv`)),
  ),
  http.post(v1("/statements/:id/paid"), answer(async (context) => money.paid(param(context, "id"), (await body<{ paid_on: string }>(context.request)).paid_on))),
  http.post(
    v1("/statements/:id/objections/:objection/answer"),
    answer(async (context) => money.answer(param(context, "id"), param(context, "objection"), (await body<{ text: string }>(context.request)).text)),
  ),
  http.get(v1("/jobs/:id/photos/:digest"), (context) => guarded("coordinator", context, () => jpeg(visit.deskPhoto(param(context, "id"), param(context, "digest")), param(context, "digest")))),
  http.post(
    v1("/jobs/:id/flags/:flag/seen"),
    answer((context) => {
      visit.seen(param(context, "id"), param(context, "flag"));
      return db.job(param(context, "id"));
    }),
  ),
  http.post(v1("/visits/:id/dispute"), (context) =>
    guarded("coordinator", context, async () => {
      const opened = visit.dispute(param(context, "id"), await body<Schemas["DisputeInput"]>(context.request));
      return HttpResponse.json(opened.dispute, { status: opened.created ? 201 : 200 });
    }),
  ),
  http.post(v1("/visits/:id/resolution"), answer(async (context) => visit.resolve(param(context, "id"), await body<Schemas["ResolutionInput"]>(context.request)), "coordinator", 201)),
  http.post(v1("/firms/:firm/link"), answer((context) => visit.renewFirmLink(param(context, "firm"), origin(context.request)))),

  http.get(v1("/subscriptions"), answer(() => hooks.list())),
  http.post(v1("/subscriptions"), answer(async ({ request }) => hooks.create(await body(request)), "coordinator", 201)),
  http.get(v1("/subscriptions/:id"), answer((context) => hooks.one(param(context, "id")))),
  http.put(v1("/subscriptions/:id"), answer(async (context) => hooks.update(param(context, "id"), await body(context.request)))),
  http.delete(v1("/subscriptions/:id"), none((context) => hooks.remove(param(context, "id")), "coordinator")),
  http.post(v1("/subscriptions/:id/pause"), answer((context) => hooks.pause(param(context, "id")))),
  http.post(v1("/subscriptions/:id/resume"), answer((context) => hooks.resume(param(context, "id")))),
  http.post(v1("/subscriptions/:id/secret"), answer((context) => hooks.renew(param(context, "id")))),
  http.post(v1("/subscriptions/:id/ping"), answer((context) => hooks.ping(param(context, "id")))),
  http.get(v1("/subscriptions/:id/deliveries"), answer((context) => hooks.deliveries(param(context, "id"), new URL(context.request.url).searchParams))),
  http.get(v1("/subscriptions/:id/deliveries/:delivery"), answer((context) => hooks.delivery(param(context, "id"), param(context, "delivery")))),
  http.post(v1("/subscriptions/:id/deliveries/:delivery/redeliver"), answer((context) => hooks.redeliver(param(context, "id"), param(context, "delivery")))),
  http.post(v1("/subscriptions/:id/replay"), answer(async (context) => hooks.replay(param(context, "id"), (await body<Schemas["ReplayRequest"]>(context.request)).after))),

  http.get(v1("/firm"), answer(() => visit.firmHome(), "firm")),
  http.get(v1("/firm/streets"), answer(() => visit.firmStreets(), "firm")),
  http.get(v1("/firm/jobs"), answer(({ request }) => visit.firmJobList(new URL(request.url).searchParams), "firm")),
  http.get(v1("/firm/jobs/:id"), answer((context) => visit.firmJobDetail(param(context, "id")), "firm")),
  http.get(v1("/firm/jobs/:id/record"), answer((context) => money.jobRecord(param(context, "id"), "firm"), "firm")),
  http.get(v1("/firm/statements"), answer(({ request }) => ({ items: money.statements(query(request), "elektro-meier").items }), "firm")),
  http.get(v1("/firm/statements/:id"), answer((context) => money.statement(param(context, "id"), "elektro-meier"), "firm")),
  http.get(v1("/firm/statements/:id/lines"), answer((context) => money.statementLines(param(context, "id"), query(context.request), "elektro-meier"), "firm")),
  http.post(v1("/firm/statements/:id/objections"), answer(async (context) => money.objectToLine(param(context, "id"), await body<C.LineObjectionInput>(context.request)), "firm", 201)),
  http.get(v1("/firm/jobs/:id/photos/:digest"), (context) => guarded("firm", context, () => jpeg(visit.firmPhoto(param(context, "id"), param(context, "digest")), param(context, "digest")))),
  http.get(v1("/firm/people"), answer(() => visit.firmPeople(), "firm")),
  http.post(v1("/firm/people/:person/link"), answer((context) => visit.createMonteurLink(param(context, "person"), origin(context.request)), "firm")),
  http.delete(v1("/firm/people/:person/link"), none((context) => visit.revokeMonteurLink(param(context, "person")), "firm")),
  http.post(v1("/firm/assignments"), answer(async ({ request }) => visit.assign(await body(request)), "firm")),
  http.post(v1("/firm/assignments/remove"), answer(async ({ request }) => visit.unassign((await body<Schemas["UnassignRequest"]>(request)).jobs), "firm")),

  http.get(v1("/field"), field((person) => visit.fieldHome(person))),
  http.get(v1("/field/jobs"), field((person, { request }) => visit.fieldDay(person, new URL(request.url).searchParams.get("day")))),
  http.get(v1("/field/serials"), field((person) => visit.fieldSerials(person))),
  http.get(v1("/field/jobs/:id"), field((person, context) => visit.fieldJobDetail(person, param(context, "id")))),
  http.get(
    v1("/field/catalogs/:version"),
    field((_person, context) => {
      if (param(context, "version") !== visit.CATALOG_VERSION) throw new db.Refusal(404, "not-found", "Das gibt es nicht.");
      return { version: visit.CATALOG_VERSION, files: CATALOG_FILES };
    }),
  ),
  http.post(v1("/field/jobs/:id/visit"), (context) =>
    guarded("monteur", context, () => {
      const started = visit.startVisit(visit.personOf(bearer(context.request)), param(context, "id"));
      return HttpResponse.json(started.visit, { status: started.created ? 201 : 200 });
    }),
  ),
  http.put(v1("/field/visits/:id/photos/:capture"), (context) =>
    guarded("monteur", context, async () => {
      const person = visit.personOf(bearer(context.request));
      const file = new Uint8Array(await context.request.arrayBuffer());
      const [id, capture] = [param(context, "id"), param(context, "capture")];
      const held = visit.heldPhoto(person, id, capture, file);
      return HttpResponse.json(held ?? visit.upload(person, id, capture, file), { status: held ? 200 : 201 });
    }),
  ),
  http.get(v1("/field/visits/:id/photos/:digest"), (context) =>
    guarded("monteur", context, () => jpeg(visit.fieldPhoto(visit.personOf(bearer(context.request)), param(context, "id"), param(context, "digest")), param(context, "digest"))),
  ),
  http.post(v1("/field/visits/:id/submit"), field(async (person, context) => visit.submit(person, param(context, "id"), await body(context.request)))),
  http.post(v1("/field/visits/:id/outcome"), field(async (person, context) => visit.outcome(person, param(context, "id"), await body(context.request)))),
  http.post(v1("/field/visits/:id/abandon"), field((person, context) => visit.abandon(person, param(context, "id")))),

  http.post(
    v1("/arrivals"),
    answer(async ({ request }) => {
      const file = (await request.formData()).get("file");
      return db.upload(file instanceof File ? file.name : "");
    }),
  ),
  http.get(v1("/arrivals/:id"), answer((context) => db.arrival(param(context, "id")))),
  http.put(
    v1("/arrivals/:id/mapping"),
    answer(async (context) => db.map(param(context, "id"), ((await context.request.json()) as Schemas["MappingRequest"]).mapping)),
  ),
  http.post(v1("/arrivals/:id/check"), answer((context) => db.check(param(context, "id")))),
  http.post(v1("/arrivals/:id/commit"), answer((context) => db.commit(param(context, "id")))),
  http.get(v1("/arrivals/:id/errors.csv"), (context) => {
    try {
      return download(db.errorsCsv(param(context, "id")), "fehler.csv");
    } catch (error) {
      if (error instanceof db.Refusal) return problem(error);
      throw error;
    }
  }),

  http.get(v1("/packages"), answer(({ request }) => ({ items: db.packages(new URL(request.url).searchParams.get("state")) }))),
  http.get(v1("/packages/:id"), answer((context) => db.packageRead(param(context, "id")))),
  http.post(v1("/packages/:id/call-off"), answer((context) => db.callOff(param(context, "id"), origin(context.request)))),

  http.get(v1("/inbox"), answer(() => db.inbox())),
  http.get(
    v1("/events"),
    answer(({ request }) => {
      const query = new URL(request.url).searchParams;
      return db.events(Number(query.get("after") ?? 0), Number(query.get("limit") ?? 100), query.get("subject") ?? undefined);
    }),
  ),

  http.post(v1("/jobs/:id/household-link"), answer((context) => household.makeLink(param(context, "id"), new URL(context.request.url).origin), "coordinator", 201)),
  http.get(v1("/household/:key"), answer((context) => household.read(param(context, "key")), true)),
  http.post(
    v1("/household/:key/day-request"),
    answer(async (context) => household.request(param(context, "key"), await body<Schemas["DayRequestInput"]>(context.request)), true),
  ),
  http.post(v1("/household/:key/alternative"), answer((context) => household.take(param(context, "key")), true)),
  http.get(v1("/offers/:key"), answer((context) => db.offer(param(context, "key")), true)),
  http.post(v1("/offers/:key/take"), answer((context) => db.take(param(context, "key")), true)),
  http.post(
    v1("/offers/:key/decline"),
    answer(async (context) => {
      const body = (await context.request.json()) as Schemas["DeclineRequest"];
      return db.decline(param(context, "key"), body.reason, body.note ?? undefined);
    }, true),
  ),

  http.get(
    v1("/dev/session"),
    answer(({ request }): Schemas["DevSession"] => {
      const query = new URL(request.url).searchParams;
      const role = (query.get("role") ?? "coordinator") as Schemas["DevRole"];
      if (role === "firm") return { token: visit.devFirmKey(), role };
      if (role === "monteur") return { token: visit.devMonteurKey(query.get("person") ?? "jonas-keller"), role };
      return { token: db.TOKEN, role };
    }, true),
  ),
  http.get(v1("/dev/sample-photos"), answer(() => visit.samplePhotos(), true)),
  http.get(v1("/dev/sample-photos/:name"), (context) =>
    guarded("open", context, () => {
      // Each time a sample is fetched it stands for a new shot of the same motif, as a camera would give.
      const name = param(context, "name");
      const retake = shots.get(name) ?? 0;
      shots.set(name, retake + 1);
      const bytes = samplePhoto(name, retake);
      if (!bytes) throw new db.Refusal(404, "not-found", "Das gibt es nicht.");
      return jpeg(bytes, param(context, "name"));
    }),
  ),
  http.get(v1("/dev/sample-scan"), answer(({ request }) => visit.sampleScan(new URL(request.url).searchParams.get("job") ?? ""), true)),
  http.get(v1("/dev/sink"), answer(() => hooks.sink(), true)),
  http.delete(v1("/dev/sink"), none(() => hooks.clearSink(), "open")),
  http.get(v1("/dev/mail"), answer(() => db.mailList(), true)),
  http.get(v1("/dev/mail/:id"), answer((context) => db.mail(param(context, "id")), true)),
  http.get(v1("/dev/clock"), answer(() => db.clock(), true)),
  http.post(v1("/dev/play"), answer(async ({ request }) => money.play((await body<{ until: C.PlayStep }>(request)).until, playHooks()), true)),
  http.put(v1("/dev/clock"), answer(async ({ request }) => db.setClock(Date.parse(((await request.json()) as Schemas["ClockSet"]).now)), true)),
  http.post(
    v1("/dev/clock/advance"),
    answer(async ({ request }) => {
      const body = (await request.json()) as Schemas["ClockAdvance"];
      return db.advance(body.days ?? 0, body.hours ?? 0);
    }, true),
  ),
  http.post(v1("/dev/reset"), () => {
    db.reset();
    return new HttpResponse(null, { status: 204 });
  }),
  http.get(v1("/dev/sample-list"), () => download(db.sampleCsv(), "liste.csv")),
];
