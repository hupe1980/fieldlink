// The mock's subscriptions: addresses checked by the service's rule, deliveries
// with their tries, the retry schedule, and the built-in test receiver.
// An address with `fail` in it answers 500 and one with `gone` answers 410;
// every other allowed address takes what it is sent.
import type { Schemas } from "../api/lite";
import { holds } from "../desk/subscriptions/filters";
import { formatDate } from "../i18n/format";
import { NO_TARGET, Refusal, world } from "./db";

type Subscription = Schemas["Subscription"];
type Delivery = Schemas["Delivery"];
type Label = Schemas["Label"];
type SubscriptionRow = Subscription & { secret: string };
type DeliveryRow = Schemas["DeliveryDetail"] & { subscription_id: string };

export type State = { subscriptions: SubscriptionRow[]; deliveries: DeliveryRow[]; sink: Schemas["SinkMessage"][] };
export const fresh = (): State => ({ subscriptions: [], deliveries: [], sink: [] });

const db = () => world.db;
const SINK = "/api/v1/dev/sink";
/** The wait before each try after the first, in seconds. */
const SCHEDULE = [5, 300, 1800, 7200, 18_000, 36_000, 50_400, 72_000, 86_400];
const MAX_TRIES = SCHEDULE.length + 1;

const secret = () => `whsec_${btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32))))}`;
/** Whether every filter holds for the envelope without `data`, as the service evaluates them. */
const matches = (filters: readonly unknown[], event: Schemas["Event"]) => {
  const { data: _data, ...attributes } = event as Record<string, unknown>;
  return filters.length > 0 && filters.every((filter) => holds(filter, attributes) === true);
};

const ADDRESS: Record<string, string> = {
  "not-https": "Die Adresse muss mit https beginnen.",
  credentials: "Die Adresse darf keine Zugangsdaten enthalten.",
  "no-host": "Die Adresse hat keinen Rechnernamen.",
  "not-public": "Diese Adresse ist nicht öffentlich erreichbar. Interne Adressen trägt der Betrieb in der Konfiguration ein.",
  "too-long": "Die Adresse ist zu lang (höchstens 2.000 Zeichen).",
};
const PRIVATE = /^(localhost|127\.|10\.|192\.168\.|169\.254\.|172\.(1[6-9]|2\d|3[01])\.|0\.|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.|\[)/;

/** Why an address is refused, or `null`. The mock's own origin is allowed, as development mode allows the service's. */
export function addressFault(url: string): string | null {
  if (url.length > 2000) return "too-long";
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return "no-host";
  }
  if (!parsed.hostname) return "no-host";
  if (parsed.username || parsed.password) return "credentials";
  if (parsed.origin === location.origin) return null;
  if (parsed.protocol !== "https:") return "not-https";
  return PRIVATE.test(parsed.hostname) || !parsed.hostname.includes(".") ? "not-public" : null;
}

function checked(input: Schemas["SubscriptionInput"]): Schemas["SubscriptionInput"] {
  const faults: Schemas["Fault"][] = [];
  const name = input.name.trim();
  if (!name || name.length > 100) faults.push({ field: "/name", code: name ? "too-long" : "missing", sentence: name ? "Der Name ist zu lang (höchstens 100 Zeichen)." : "Bitte einen Namen angeben." });
  if (input.filters.length === 0) faults.push({ field: "/filters", code: "missing", sentence: 'Bitte mindestens einen Filter angeben, für alle Ereignisse {"prefix": {"type": "de.fieldlink."}}.' });
  else if (input.filters.length > 10) faults.push({ field: "/filters", code: "too-many", sentence: "Ein Abo hat höchstens 10 Filter." });
  // The mock evaluates no expression language: a `sql` filter is the service's.
  input.filters.forEach((filter, index) => {
    if (holds(filter, {}) === undefined) faults.push({ field: `/filters/${index}`, code: "invalid-filter", sentence: "Diesen Filter prüft nur der Dienst, nicht die Übung." });
  });
  if (faults.length > 0) throw new Refusal(422, "invalid-input", "Das Abo lässt sich so nicht speichern.", faults);
  const fault = addressFault(input.url.trim());
  if (fault) throw new Refusal(422, "address-refused", ADDRESS[fault] ?? "", [{ field: "/url", code: fault, sentence: ADDRESS[fault] ?? "" }]);
  return { name, url: input.url.trim(), filters: input.filters };
}

const row = (id: string): SubscriptionRow => {
  const found = db().subscriptions.find((candidate) => candidate.id === id);
  if (!found) throw world.notFound();
  return found;
};

/** A subscription as it is read: with its counts, and never with a secret. */
function view({ secret: _secret, ...subscription }: SubscriptionRow): Subscription {
  const own = db().deliveries.filter((delivery) => delivery.subscription_id === subscription.id);
  return {
    ...subscription,
    pending: own.filter((delivery) => delivery.state === "pending").length,
    failed: own.filter((delivery) => delivery.state === "failed").length,
    last_delivered_at: own.filter((delivery) => delivery.delivered_at).map((delivery) => delivery.delivered_at ?? "").sort().at(-1) ?? null,
  };
}

export const list = (): Schemas["SubscriptionList"] => ({ items: db().subscriptions.map(view) });
export const one = (id: string) => view(row(id));

export function create(input: Schemas["SubscriptionInput"]): Schemas["SubscriptionSecret"] {
  const valid = checked(input);
  if (db().subscriptions.length >= 20) throw new Refusal(413, "limit", "Mehr als 20 Abos gibt es nicht.");
  const made: SubscriptionRow = { id: world.id("sub"), ...valid, state: "active", paused: null, created_at: world.iso(db().now), secret_renewed_at: null, previous_secret_until: null, pending: 0, failed: 0, last_delivered_at: null, secret: secret() };
  db().subscriptions.push(made);
  world.save();
  return { subscription: view(made), secret: made.secret };
}

export function update(id: string, input: Schemas["SubscriptionInput"]): Subscription {
  Object.assign(row(id), checked(input));
  world.save();
  return one(id);
}

export function pause(id: string): Subscription {
  const found = row(id);
  if (found.state === "active") Object.assign(found, { state: "paused", paused: { reason: { code: "manual", label: "von Hand angehalten" }, at: world.iso(db().now) } });
  world.save();
  return one(id);
}

export function resume(id: string): Subscription {
  Object.assign(row(id), { state: "active", paused: null });
  world.save();
  pass();
  return one(id);
}

export function renew(id: string): Schemas["SubscriptionSecret"] {
  const found = row(id);
  Object.assign(found, { secret: secret(), secret_renewed_at: world.iso(db().now), previous_secret_until: world.iso(db().now + 86_400_000) });
  world.save();
  return { subscription: view(found), secret: found.secret };
}

export function remove(id: string) {
  row(id);
  db().subscriptions = db().subscriptions.filter((candidate) => candidate.id !== id);
  db().deliveries = db().deliveries.filter((delivery) => delivery.subscription_id !== id);
  world.save();
}

// ── Delivery ─────────────────────────────────────────────────────────────────

const publicDelivery = ({ subscription_id: _s, tries: _t, ...delivery }: DeliveryRow): Delivery => delivery;

const errorOf = (status: number): Label => (status === 410 ? { code: "gone", label: "Adresse gibt es nicht mehr" } : { code: "status", label: `Antwort ${status}` });

/** One try: what the receiver would answer. The test receiver keeps what it gets. */
function attempt(subscription: SubscriptionRow, delivery: DeliveryRow, envelope: Record<string, unknown>) {
  const refused = addressFault(subscription.url);
  const url = new URL(subscription.url, location.origin);
  const toSink = url.origin === location.origin && url.pathname === SINK;
  const status = refused ? null : /gone/.test(subscription.url) ? 410 : /fail/.test(subscription.url) ? 500 : toSink ? 204 : 200;
  const ok = status !== null && status < 300;
  // A try that was due while the clock jumped happened when it was due.
  const due = delivery.next_attempt_at && Date.parse(delivery.next_attempt_at) <= db().now ? Date.parse(delivery.next_attempt_at) : db().now;
  const at = world.iso(due);
  if (toSink && ok) {
    db().sink.unshift({ received_at: at, webhook_id: delivery.event_id, webhook_timestamp: String(Math.floor(db().now / 1000)), type: delivery.type, subject: delivery.subject, signature_valid: true, body: envelope as Schemas["SinkMessage"]["body"] });
    db().sink.length = Math.min(db().sink.length, 100);
  }
  const error = ok ? null : status === null ? { code: "address-refused", label: "Adresse nicht erlaubt" } : errorOf(status);
  delivery.attempts += 1;
  delivery.tries.push({ number: delivery.attempts, at, status, duration_ms: ok ? 82 : 140, error });
  delivery.last_status = status;
  delivery.last_error = error;
  if (ok) Object.assign(delivery, { state: "delivered", delivered_at: at, next_attempt_at: null });
  else if (status === 410 || delivery.attempts >= MAX_TRIES) {
    Object.assign(delivery, { state: "failed", next_attempt_at: null });
    if (delivery.kind !== "ping") {
      Object.assign(subscription, { state: "paused", paused: { reason: status === 410 ? { code: "gone", label: "Adresse gibt es nicht mehr" } : { code: "exhausted", label: "Zustellung fehlgeschlagen" }, at } });
    }
  } else if (delivery.kind === "ping") Object.assign(delivery, { state: "failed", next_attempt_at: null });
  else delivery.next_attempt_at = world.iso(due + (SCHEDULE[delivery.attempts - 1] ?? 86_400) * 1000);
  return { ok, status, error };
}

const envelopeAt = (position: number) => db().events[position - 1] as unknown as Record<string, unknown> | undefined;

function send(subscription: SubscriptionRow, position: number, kind: "event" | "replay") {
  const event = db().events[position - 1];
  if (!event) return null;
  const delivery: DeliveryRow = {
    id: world.id("del"),
    subscription_id: subscription.id,
    kind,
    event_id: event.id,
    position,
    type: event.type,
    subject: event.subject ?? null,
    state: "pending",
    attempts: 0,
    next_attempt_at: world.iso(db().now),
    last_status: null,
    last_error: null,
    created_at: world.iso(db().now),
    delivered_at: null,
    tries: [],
  };
  db().deliveries.unshift(delivery);
  attempt(subscription, delivery, event as unknown as Record<string, unknown>);
  return delivery;
}

/** An event was written: every active subscription that matches gets it. */
export function enqueue(position: number) {
  const event = db().events[position - 1];
  if (!event) return;
  for (const subscription of db().subscriptions) {
    if (subscription.state === "active" && matches(subscription.filters, event)) send(subscription, position, "event");
  }
}

/** The delivery pass: every waiting delivery that is due is tried again. */
export function pass() {
  for (const delivery of [...db().deliveries].reverse()) {
    const subscription = db().subscriptions.find((candidate) => candidate.id === delivery.subscription_id);
    while (subscription?.state === "active" && delivery.state === "pending" && delivery.next_attempt_at && Date.parse(delivery.next_attempt_at) <= db().now) {
      attempt(subscription, delivery, envelopeAt(delivery.position ?? 0) ?? {});
    }
  }
}

export function ping(id: string): Schemas["PingResult"] {
  const subscription = row(id);
  const delivery: DeliveryRow = {
    id: world.id("del"),
    subscription_id: id,
    kind: "ping",
    event_id: world.id("evt"),
    position: null,
    type: "de.fieldlink.test.ping",
    subject: null,
    state: "pending",
    attempts: 0,
    next_attempt_at: null,
    last_status: null,
    last_error: null,
    created_at: world.iso(db().now),
    delivered_at: null,
    tries: [],
  };
  db().deliveries.unshift(delivery);
  const envelope = { specversion: "1.0", id: delivery.event_id, source: "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt", type: delivery.type, time: delivery.created_at, datacontenttype: "application/json", data: {} };
  const { ok, status, error } = attempt(subscription, delivery, envelope);
  world.save();
  return { delivered: ok, status, duration_ms: delivery.tries[0]?.duration_ms ?? 0, error, delivery_id: delivery.id };
}

export function deliveries(id: string, query: URLSearchParams): Schemas["DeliveryList"] {
  row(id);
  const state = query.get("state");
  const found = db().deliveries.filter((delivery) => delivery.subscription_id === id && (!state || delivery.state === state));
  const start = Number(query.get("cursor") ?? 0);
  const limit = Math.min(Number(query.get("limit") ?? 50), 500);
  return { items: found.slice(start, start + limit).map(publicDelivery), next_cursor: start + limit < found.length ? String(start + limit) : null };
}

const deliveryRow = (id: string, deliveryId: string): DeliveryRow => {
  const found = db().deliveries.find((delivery) => delivery.id === deliveryId && delivery.subscription_id === id);
  if (!found) throw world.notFound();
  return found;
};
export const delivery = (id: string, deliveryId: string): Schemas["DeliveryDetail"] => {
  const { subscription_id: _s, ...detail } = deliveryRow(id, deliveryId);
  return detail;
};

export function redeliver(id: string, deliveryId: string): Delivery {
  const first = deliveryRow(id, deliveryId);
  const again = first.kind === "ping" ? null : send(row(id), first.position ?? 0, "replay");
  if (!again) throw new Refusal(409, "wrong-state", "Ein Testereignis wird nicht erneut gesendet. Bitte ein neues Testereignis senden.");
  world.save();
  return publicDelivery(again);
}

export function replay(id: string, after: number): Schemas["ReplayResult"] {
  const subscription = row(id);
  let enqueued = 0;
  for (let position = after + 1; position <= db().events.length; position += 1) {
    const event = db().events[position - 1];
    if (event && matches(subscription.filters, event) && send(subscription, position, "replay")) enqueued += 1;
  }
  if (enqueued > 10_000) throw new Refusal(413, "limit", "Mehr als 10.000 Ereignisse auf einmal gehen nicht.");
  world.save();
  return { enqueued };
}

export const sink = (): Schemas["SinkList"] => ({ items: db().sink });
export function clearSink() {
  db().sink = [];
  world.save();
}

export function inboxItems(): Schemas["InboxItem"][] {
  return db()
    .subscriptions.filter((subscription) => subscription.state === "paused" && subscription.paused && subscription.paused.reason.code !== "manual")
    .map((subscription) => ({
      kind: "subscription-paused" as const,
      title: `Abo ‚${subscription.name}‘ angehalten`,
      reason: subscription.paused?.reason.code === "gone" ? "Der Empfänger meldet: Adresse gibt es nicht mehr." : `Zustellung seit ${formatDate(subscription.paused?.at ?? "")} fehlgeschlagen.`,
      since: subscription.paused?.at ?? world.iso(db().now),
      count: 1,
      action: { label: "Zustellprotokoll zeigen", kind: "show-subscription" as const },
      ...NO_TARGET,
      subscription_id: subscription.id,
    }));
}
