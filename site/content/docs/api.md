+++
title = "The HTTP interface"
description = "The OpenAPI document and where it is served, credentials, roles and link keys, RFC 9457 refusals with their codes and statuses, Idempotency-Key, and events with their schemas."
weight = 70

[extra]
group = "Reference"
head_title = "The HTTP interface: OpenAPI, credentials, refusals, idempotency and events"
+++

Everything the screens and the command line do, they do over one documented HTTP
interface under `/api/v1`. Bodies are JSON. Times are RFC 3339 in UTC and come
from the service's [clock](@/docs/running.md#the-simulated-clock). What a person
reads in an answer (labels, sentences) is German; what a program reads (codes,
states, types) is English and stable.

## The OpenAPI document

The interface is described by one OpenAPI 3.1 document, generated from the routes
and types that serve it.

- The service serves it at `GET /openapi.json`. Outside
  [development mode](@/docs/running.md#development-mode) that needs a credential.
- `fieldlinkd openapi` prints it without a database.
- The repository holds it as
  [`services/fieldlinkd/openapi.json`](https://github.com/hupe1980/fieldlink/blob/main/services/fieldlinkd/openapi.json);
  a check fails when the file and the service differ.

| Routes | What they are for |
|---|---|
| `/api/v1/jobs` | [Job documents](@/docs/job-document.md): send, list, read, cancel, and why a firm has a job. |
| `/api/v1/arrivals` | [Importing a list](@/docs/import.md): upload, mapping, check, commit, error list. |
| `/api/v1/packages`, `/api/v1/inbox` | [Pakete](@/docs/pakete.md): list, read, call off; the Eingang. |
| `/api/v1/offers/{key}` | The firm's [offer](@/docs/pakete.md#the-offer-page): read, take, decline. |
| `/api/v1/events` | The [events](#events). |
| `/api/v1/erasures` | A client system's [erasure](#erasure) of a household. |
| `/api/v1/me` | The role of the credential, the Auftraggeber and the service's time. |
| `/api/v1/dev` | [Development mode](@/docs/running.md#development-mode) only. |
| `/health/live`, `/health/ready` | The [probes](@/docs/running.md#probes). |

Lists of jobs are paged with `limit` (100 by default, at most 500) and the
`next_cursor` of the page before. `GET /api/v1/jobs?q=` finds jobs by the
beginning of a reference, a serial, a street, a postcode or a customer's name.

## Credentials and roles

A request carries `Authorization: Bearer <token>`. Nothing else is a credential:
a token in the address is not accepted.

```sh
TOKEN=$(curl -s "http://127.0.0.1:8080/api/v1/dev/session?role=coordinator" | jq -r .token)
curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8080/api/v1/me
```

```json
{"role":"coordinator","auftraggeber":{"id":"stadtwerke-musterstadt","name":"Stadtwerke Musterstadt"},"clock":{"now":"2026-11-19T07:00:09Z","simulated":true},"development":true}
```

A credential stands for one of three roles, or it is the key of a link. The
coordinator's token is [configured](@/docs/running.md#configuration) as its
SHA-256 digest, never as the token. A client system brings an access token of
its operator's identity provider instead (below).

| Credential | Who | May |
|---|---|---|
| `coordinator` | A person coordinating the work. | Everything on the Auftraggeber's side. |
| `system` | A client system, such as the Auftraggeber's ERP. | Send, read and cancel jobs, ask why, read results, photos and events; accept or object to a submitted job; read statements and Akten and export a bundle. |
| `subscriber` | A system that only follows what happens. | Read events, and nothing else. |
| `flf_…` | A firm's office, by its [workspace link](@/docs/einsatz.md#the-two-links). | The routes under `/api/v1/firm`, for that firm: its jobs with their money, its statements and their objections, its Akten without marks. |
| `flm_…` | A Monteur, by his link. | The routes under `/api/v1/field`, for his jobs. |

Importing a list, Pakete, the Eingang,
[subscriptions](@/docs/webhooks.md), recording a statement's paid date and
answering a firm's objection to a line are the coordinator's. A subscriber reads
no statement and no Akte. The firm's office never sees a mark of the
[acceptance](@/docs/acceptance.md#marks-and-the-sample).

`GET /.well-known/fieldlink-keys.json` takes no credential: it publishes the
[public keys](@/docs/keys.md#publishing) that sign bundles and statements.

A missing, wrong, ended or expired credential of any kind gets one and the same
`401`. A valid one on a route of another kind gets `403`. An id outside a link's
reach answers `404`, exactly as an id that does not exist.

### Client systems

A client system (the Auftraggeber's ERP, esales, telco) holds no secret it shares
with fieldlink. It asks its operator's identity provider for an access token
(OAuth 2.0, a JWT as RFC 9068 describes) and sends it as the bearer:

| Claim | Must be |
|---|---|
| signature | RS256, ES256 or EdDSA, by a key of `machines.jwks_file`, chosen by `kid`; `none` and HMAC never pass |
| `iss` | `machines.issuer` |
| `aud` | contains `machines.audience` |
| `exp`, `nbf` | the token is valid now, within 60 seconds |
| `sub` | names the caller; it is recorded wherever the service writes who acted |
| `scope` | contains `fieldlink:system` or `fieldlink:subscriber` |

A key rotation is a JWK set with the old and the new key during the overlap. A
token that fails any of these is the same `401` as a wrong token. Development
mode keeps static tokens for both roles, on loopback only.

Two groups of routes take no token. The probes need nothing. The routes under
`/api/v1/offers/{key}` take the key of the e-mailed link instead: whoever holds
the link may read and answer that one offer.

## Refusals

Every refusal is `application/problem+json` as RFC 9457 describes it:

```json
{"code":"unauthorised","detail":"Die Anfrage braucht ein gültiges Zugangstoken im Authorization-Header (Authorization: Bearer …). In der Adresse wird keines angenommen.","status":401,"title":"Nicht angemeldet","type":"https://fieldlink.dev/problems/unauthorised"}
```

| Member | Meaning |
|---|---|
| `type` | `https://fieldlink.dev/problems/<code>`. |
| `title` | A short German title of the code. |
| `status` | The HTTP status. |
| `detail` | A German sentence a person can read and act on. |
| `code` | The stable code. A program decides by this. |
| `faults` | Where there are any: what is wrong, each with `field`, `code` and `sentence`. |

| `code` | Status | When |
|---|---|---|
| `unauthorised` | 401 | No valid token. |
| `forbidden` | 403 | The role may not do this, or an answer to an offer did not come from the offer's page. |
| `not-found` | 404 | Nothing under this address. An offer key that leads nowhere gets the same answer whatever was wrong with it. |
| `invalid-input` | 422 | The request cannot be read or breaks a rule. |
| `idempotency-mismatch` | 422 | The `Idempotency-Key` was used with another request. |
| `limit` | 413 | A stated limit was exceeded; `detail` names it. |
| `unsupported-file` | 415 | An upload is no spreadsheet, or a photo is no JPEG. |
| `conflict` | 409 | The request collides with what is stored. |
| `wrong-state` | 409 | The action does not fit the state of its subject, such as a second answer to an offer. |
| `not-eligible` | 409 | The firm or the person may not do the work; `faults` carry the [reasons](@/docs/eligibility.md#the-reasons) at `/firm` or `/person`, and `from` the earliest day that cures them, or `null`. |
| `not-complete` | 422 | A [visit](@/docs/visit.md#a-visit-that-is-done) was submitted whose evidence is not complete; `faults` name each unmet item. |
| `already-started` | 409 | A job is cancelled while a visit is open; `started_at` says since when. |
| `address-refused` | 422 | A subscription's [address](@/docs/webhooks.md#the-address) is not allowed; the fault at `/url` says why. |
| `erased` | 410 | The household's data of the job was [erased](#erasure): its Akte and result documents. |
| `unavailable` | 503 | The service cannot reach its database. |
| `internal` | 500 | A fault of the service. The cause goes to the log, never to the answer. |

A role that may not do something:

```json
{"code":"forbidden","detail":"Das ist der Koordination vorbehalten; das Zugangstoken eines Fremdsystems reicht dafür nicht.","status":403,"title":"Nicht erlaubt","type":"https://fieldlink.dev/problems/forbidden"}
```

A request with documents or rows is not refused because one of them has a fault:
it answers `200` and reports each
[fault](@/docs/job-document.md#faults) with its document.

Every answer of the interface carries `Cache-Control: no-store`,
`Referrer-Policy: no-referrer` and `X-Content-Type-Options: nosniff`.

## Idempotency-Key

A client that does not know whether its `POST` arrived sends it again with the
same `Idempotency-Key` header: 1 to 200 visible ASCII characters of its choosing.

- The same key with the same request within 24 hours gets the stored answer, with
  the header `Idempotent-Replayed: true`. Nothing happens twice.
- The same key with another method, address or body is refused with
  `idempotency-mismatch`.
- While the first request still runs, a second with its key gets `conflict`.
- An answer with a status of 500 or above is not stored, so the retry acts.

Keys are kept per role. The header works on every `POST` that needs a token, with
two exceptions: making a subscription and renewing its secret answer with a
secret that is shown once, so their answers are never stored and a key on them
is ignored. A call-off sent twice with one key:

```sh
curl -si -X POST -H "Authorization: Bearer $TOKEN" -H 'Idempotency-Key: call-off-1' \
  http://127.0.0.1:8080/api/v1/packages/01a1f5fe-be1f-73f3-8682-b33573b969c0/call-off
```

```text
HTTP/1.1 200 OK
content-type: application/json
idempotent-replayed: true
```

(The headers of the second answer that concern it.) Without the key the second
call-off is refused, because the Paket is offered already:

```json
{"code":"wrong-state","detail":"Das Paket ist im Zustand „Abgerufen“. Abrufen geht nur, solange es vorgeschlagen oder offen ist.","status":409,"title":"Im jetzigen Zustand nicht möglich","type":"https://fieldlink.dev/problems/wrong-state"}
```

Jobs have a second guard that needs no header: a
[reference is stored once](@/docs/job-document.md#sending-documents).

## Events

Every change of a job or a Paket is recorded as an event, in the transaction of
the change: there is no change without its event and no event without its change.
A subscriber reads them with `GET /api/v1/events`; each of the three roles may.
A [subscription](@/docs/webhooks.md) has them sent instead.

```sh
curl -s -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:8080/api/v1/events?limit=2"
```

```json
{
  "items": [
    {
      "specversion": "1.0",
      "id": "01a1f604-953a-74cd-b855-062a3696484e",
      "source": "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt",
      "type": "de.fieldlink.job.created",
      "time": "2026-11-19T07:00:00.898066Z",
      "subject": "PM-4711",
      "datacontenttype": "application/json",
      "dataschema": "https://fieldlink.dev/schemas/events/v1/de.fieldlink.job.created.json",
      "dataclassification": "confidential",
      "dataregulation": "GDPR",
      "datacategory": "standard",
      "sequence": "1",
      "partitionkey": "PM-4711",
      "data": {
        "client_reference": "PM-4711",
        "covered": true,
        "firm": "elektro-meier",
        "job_id": "01a1f604-952a-7170-806c-ec3ecd289e85",
        "job_type": "zaehlerwechsel"
      }
    },
    {
      "specversion": "1.0",
      "id": "01a1f604-953a-74cd-b855-062b57ab2da6",
      "source": "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt",
      "type": "de.fieldlink.visit.failed",
      "time": "2026-11-20T09:12:40.120311Z",
      "subject": "PM-4712",
      "datacontenttype": "application/json",
      "dataschema": "urn:open-utility-stack:appointment:1",
      "dataclassification": "confidential",
      "dataregulation": "GDPR",
      "datacategory": "standard",
      "sequence": "4",
      "partitionkey": "PM-4712",
      "data": {
        "profile": "appointment@1",
        "client_reference": "PM-4712",
        "appointment": { "id": "01a1f63b-77a0-7b20-9a1e-3c3f5d1e2a40" },
        "status": "failed",
        "on": { "date": "2026-11-20", "zone": "Europe/Berlin" },
        "performer": "Elektro Meier GmbH",
        "reason": "Niemand angetroffen",
        "responsible": "nobody",
        "extensions": {
          "de.fieldlink": {
            "job_id": "01a1f604-952a-7170-806c-ec3f81094159",
            "visit_id": "01a1f63b-77a0-7b20-9a1e-3c3f5d1e2a40",
            "attempt": 1,
            "attempts_allowed": 2,
            "firm": "elektro-meier",
            "outcome": { "code": "nobody-home", "label": "Niemand angetroffen" },
            "reason": null,
            "photo": false,
            "final": false,
            "ended_at": "2026-11-20T09:12:40Z"
          }
        }
      }
    }
  ],
  "next": 2
}
```

**Reading.** `items` are in the order the events were recorded. Keep `next` and
pass it as `after` to get what follows; `limit` is 100 by default and at most
500. A page with no items returns the `after` it was given, so a subscriber asks
again with the same value later. Events are never changed or removed.
`subject` reads the events of one subject only, matched exactly (a job's
reference, a Paket's or a statement's id), with `after`, `limit` and `next` as above.

**The envelope** is CloudEvents 1.0 in structured JSON. A receiver routes on
`dataschema` and correlates on `data.client_reference`; `source` and `id`
together identify an event, so a receiver drops a second delivery by that pair.

| Attribute | Value |
|---|---|
| `id` | A UUID, unique per event. |
| `source` | `urn:fieldlink:fieldlinkd:tenant:<id of the Auftraggeber>`. |
| `type` | One of the types below. |
| `time` | When it happened, by the service's clock. |
| `subject` | The client's reference for an event about a job, the Paket's or statement's id otherwise. |
| `dataschema` | For a visit fact `urn:open-utility-stack:appointment:1`; otherwise `https://fieldlink.dev/schemas/events/v1/<type>.json`, the `$id` of the type's JSON Schema. |
| `dataclassification` | `confidential`; `public` only for the test event. |
| `dataregulation`, `datacategory` | `GDPR` and `standard` on every event about a job or a statement: a household's order, a firm that may be one person. |
| `sequence` | On events about a job and a statement: the event's number among its subject's events, from 1, as a string. It has no gap and no double. |
| `partitionkey` | On events about a job: the client's reference, so a broker keeps a job's events in order. |
| `data` | What happened, by the schema `dataschema` names. |

**The client's reference.** Every event about a job carries the reference the
client gave the job as `data.client_reference`, byte for byte, and the same value
as `subject`. A Paket's events are about the Paket and list no jobs, so they stay
small whatever the Paket holds: when the firm takes it or not, each job gets its
own `job.placed` or `job.unplaced` with its reference. A statement's events lead
to the statement, whose lines carry each job's reference.

**The types.** fieldlink's own schemas are closed (`additionalProperties: false`),
published with this site and kept in the repository under `schemas/events/v1/`.

| Type | Recorded when |
|---|---|
| [`de.fieldlink.job.created`](../../schemas/events/v1/de.fieldlink.job.created.json) | A job document passed every rule and was stored. |
| [`de.fieldlink.job.placed`](../../schemas/events/v1/de.fieldlink.job.placed.json) | A firm took the job's Paket. |
| [`de.fieldlink.job.unplaced`](../../schemas/events/v1/de.fieldlink.job.unplaced.json) | The firm declined the job's Paket, or the answer deadline passed. |
| [`de.fieldlink.visit.scheduled`](../../schemas/events/v1/de.fieldlink.visit.scheduled.json) | The firm agreed the day, and perhaps a window, with the customer. `appointment@1` `confirmed`. |
| [`de.fieldlink.visit.failed`](../../schemas/events/v1/de.fieldlink.visit.failed.json) | A visit ended with an [outcome](@/docs/visit.md#a-visit-that-cannot-be-done). `appointment@1` `failed`; `final` in the extension says whether it ended the job. |
| [`de.fieldlink.job.submitted`](../../schemas/events/v1/de.fieldlink.job.submitted.json) | A visit was submitted and is complete. `appointment@1` `completed`; the extension names the [result](@/docs/result-document.md) by shape, address and digest. |
| [`de.fieldlink.job.cancelled`](../../schemas/events/v1/de.fieldlink.job.cancelled.json) | The client cancelled the job. `appointment@1` `cancelled`. |
| [`de.fieldlink.job.failed`](../../schemas/events/v1/de.fieldlink.job.failed.json) | The last allowed visit failed, or an outcome ended the job. Recorded directly after that visit's `visit.failed`. |
| [`de.fieldlink.job.accepted`](../../schemas/events/v1/de.fieldlink.job.accepted.json) | A submitted job was [accepted](@/docs/acceptance.md): by silence (`lapsed`), by a person or by a system, with the date and any reserved defects. |
| [`de.fieldlink.job.returned`](../../schemas/events/v1/de.fieldlink.job.returned.json) | An objection returned the job to its firm, with the defects' codes and labels and how often it was returned; never the note. |
| [`de.fieldlink.statement.sealed`](../../schemas/events/v1/de.fieldlink.statement.sealed.json) | A firm's [weekly statement](@/docs/statements.md) was sealed: id, firm, week, line count, due day, digest and address; no amount. |
| [`de.fieldlink.statement.paid`](../../schemas/events/v1/de.fieldlink.statement.paid.json) | The coordinator recorded the day a statement was paid. |
| [`de.fieldlink.paket.offered`](../../schemas/events/v1/de.fieldlink.paket.offered.json) | A Paket was called off to its firm. |
| [`de.fieldlink.paket.taken`](../../schemas/events/v1/de.fieldlink.paket.taken.json) | The firm took the Paket. |
| [`de.fieldlink.paket.unplaced`](../../schemas/events/v1/de.fieldlink.paket.unplaced.json) | The firm declined the Paket, or the answer deadline passed. |
| `de.fieldlink.erasure.confirmed` | fieldlink answered an [erasure](#erasure): the `erasure@1` Confirmation, `dataschema` `urn:open-utility-stack:erasure:1#/$defs/Confirmation`, `subject` the erased person's reference. |

A call-off records `paket.offered` and no event per job; the jobs' histories
keep the change. A statement's events have the statement's id as `subject` and
`sequence` 1 for `sealed`, 2 for `paid`.

A visit's events are job events: their `subject` is the job's reference and they
count in its `sequence`. An assignment without an agreed day, a started or
abandoned visit and an acknowledged flag record no event.
`de.fieldlink.test.ping` is the
[test event](@/docs/webhooks.md#the-test-event-and-the-log) of a subscription
and is never in this log.

**Visit facts as `appointment@1`.** A day agreed, a visit done or failed and a
cancelled job are published once each, in the Open Utility Stack's role contract
[`appointment@1`](https://hupe1980.github.io/open-utility-stack/contracts/profiles/appointment@1.schema.json)
(TMF646 Appointment), so a receiver that decides on missed visits reads any
field-service system the same way. fieldlink's own detail is under
`extensions["de.fieldlink"]`, by the type's schema above.

| Type | `status` | `on` | Other fields |
|---|---|---|---|
| `visit.scheduled` | `confirmed` | the agreed day | `from` and `until` when a window was agreed, `performer` |
| `job.submitted` | `completed` | the Berlin day the visit ended | `performer` |
| `visit.failed` | `failed` | the Berlin day the visit ended | `performer`; `reason`, the outcome's German label; `responsible`: `customer`, `firm`, `client` or `nobody` |
| `job.cancelled` | `cancelled` | the Berlin day of the cancel | `reason`, the cause's German label; `cancelled_at`; `cancelled_by` `client`; `performer` once a firm had the job |

`appointment.id` is the visit's id, or the job's where no visit exists (an agreed
day, a cancel). `on` is a calendar day in Europe/Berlin: a visit that ends at
00:30 in Berlin is on that day, whatever the UTC date.

**`data` stands on its own.** It holds ids, codes, counts and labels, and never
an address, a customer's or a Monteur's name, a person's id, a serial, a reading,
a note or a photo's digest, and no sentence a person wrote: the reason of a
cancel is read with the job, as `reason` of its history entry, and a firm's note
to a decline with the Paket. A subscriber that needs more reads the job or its
result with its own credential.

**Versions.** Events are a contract with subscribers the service does not know.

- A type is never renamed.
- An additional field keeps the schema's URI and is listed in the changelog;
  removing a field or changing its type or meaning is a new major version, a
  new path (`/v2/`).
- The role contract changes only with the stack's own version (`appointment:2`).

## Erasure

The Auftraggeber is the controller of its households' data, fieldlink its
processor. When it erases a person, its system tells fieldlink with the Open
Utility Stack's
[`erasure@1`](https://hupe1980.github.io/open-utility-stack/contracts/profiles/erasure@1.schema.json):
`POST /api/v1/erasures` with the CloudEvent in structured mode, as the system or
the coordinator, at most 64 KiB and 100 references.

```json
{"specversion":"1.0","id":"0193a1b2-7c3d-7e4f-8a9b-0c1d2e3f4a5b","source":"urn:esales:customerd:tenant:stadtwerke-musterstadt","type":"de.esales.party.erased","dataschema":"urn:open-utility-stack:erasure:1","data":{"profile":"erasure@1","subject":{"kind":"job","id":"PM-4712"},"also_known_as":[{"kind":"device","id":"1ESY1160123456"}],"basis":"request","erased_at":"2026-11-19T07:30:00Z"}}
```

- **Which jobs.** `subject` and `also_known_as`, compared for equality: kind `job`
  with the client's reference, kind `device` with the serial or an asset id,
  every other kind with the job's `assets`.
- **What goes.** The customer's name and the address (also from the stored job
  document), the reasons in the history, the visits' notes and captures, the
  photos and their files, the result documents and the notes of objections. A
  job still open is cancelled first, and an open visit ends as abandoned. The job
  type's `retention` does not hold an erasure: the Auftraggeber decides
  (Art. 28(3)(g) GDPR), so a client that needs the evidence exports the Akte
  first.
- **What stays.** The job with its reference, type, dates and state, the digests,
  and the Gutschriften: a statement is a self-billed invoice and is kept eight
  years.
- **The answer** is the profile's Confirmation, in the response and as
  `de.fieldlink.erasure.confirmed` to the subscriptions, never to `confirm_to`:
  `none-held` when no job matched, `retained` with `invoices` and the last day
  while a Gutschrift holds a matched job's reference or may still, `anonymised`
  otherwise.
- **Again.** The same `source` and `id` answer the same Confirmation; with another
  `data` or from another caller, `conflict`.

An erased job shows `erased_at`; its Akte and result documents answer `erased`.

## Agents (MCP)

An operator's assistant reads fieldlink over MCP: `POST /mcp`, Streamable HTTP,
stateless, with the coordinator's token. Every tool only reads and is the twin of a
`GET` operation: it runs that operation's handler and answers with what the
operation answers, so an assistant sees exactly what the Desk shows and refuses
exactly whom the Desk refuses. Nothing on this surface accepts, objects, cancels or
pays.

| Tool | Level | Twin | Reads |
|---|---|---|---|
| `find_jobs` | `read` | `GET /api/v1/jobs` | jobs by the start of a reference, serial, street, postcode or name, or by state |
| `job` | `read` | `GET /api/v1/jobs/{id}` | one job with history, visits, result, acceptance and money |
| `why` | `read` | `GET /api/v1/jobs/{id}/why` | why a firm has the job, and „Darf die Firma?“ with its reasons |
| `inbox` | `read` | `GET /api/v1/inbox` | the Eingang |
| `packages` | `read` | `GET /api/v1/packages` | the Pakete |
| `statements` | `read` | `GET /api/v1/statements` | the weekly statements |

Each tool states its level in `_meta["x-mcp"]` and a read-only annotation, and its
twin carries `x-mcp {tool, level}` in the OpenAPI document. The service refuses to
start, naming the tool, when a served tool has no declared level or its twin is
missing. A list returns at most 50 rows; a request body over 64 KiB is refused.
Text people wrote (a cancel reason, an objection's note) arrives as data, and the
server's instructions say so.
