# fieldlinkd

The fieldlink daemon. One Auftraggeber's jobs arrive as documents over REST or as
a spreadsheet, are checked by the same rules, fall into the lots of the firms'
frameworks, form packages, are called off to a firm by e-mail and taken from a
link. The firm assigns them to its Monteure from a workspace, agreeing a day, a
half day or a window with the customer; a Monteur does the visit in the field app;
the result is stored and its event is sent to subscribers. A failed visit the
customer disputes owes nothing until the coordinator resolves it. The submission
is the firm's completion notice: silence accepts the job after its window, an
objection returns it for rework, and each firm's week is sealed as a signed
statement. Each job's record answers the three questions and is exported as a
signed bundle anyone can check offline.
Everything it decides it takes from [`fieldlink-core`](../../crates/fieldlink-core); what it
adds is PostgreSQL, HTTP, files and time.

## Run it

```console
$ just web-install  # once: the screens' packages
$ just dev          # PostgreSQL in Docker, the screens, development mode
```

Then open <http://127.0.0.1:8080/dev>. Without `just`:

```console
$ docker compose up -d --wait postgres
$ FIELDLINK_ENVIRONMENT=development \
  FIELDLINK_DATABASE_URL=postgres://fieldlink_app:fieldlink_app@127.0.0.1:55433/fieldlink \
  FIELDLINK_MIGRATION_URL=postgres://fieldlink_owner:fieldlink_owner@127.0.0.1:55433/fieldlink \
  FIELDLINK_DATA_DIR=examples/musterstadt FIELDLINK_CATALOG_DIR=catalog/example-msb \
  FIELDLINK_CLOCK=simulated:2026-11-19T08:00:00+01:00 \
  cargo run -p fieldlinkd
```

Development mode has the sample Stadtwerk, a clock that can be set, an outbox
instead of a mail server, link keys on request, sample photos, a receiver for
webhooks at its own address, and the routes under `/api/v1/dev`; it listens on
loopback only unless `dev_public = true`. None of that exists otherwise.

## Configuration

`fieldlinkd.toml` (or `--config <file>`), each key also as `FIELDLINK_<KEY>`
(`FIELDLINK_TOKENS_COORDINATOR`, `FIELDLINK_SMTP_URL`). A configuration with a
fault refuses the start and names every fault.

| Key | Meaning |
|---|---|
| `environment` | `development` or `production` (default) |
| `listen` | default `127.0.0.1:8080` |
| `ops_listen` | the operations listener with `/livez`, `/readyz` and `/metrics`; default `127.0.0.1:8081`, never `listen` |
| `public_url` | the origin in offer links; `https` outside development mode |
| `database_url` | the runtime role, which owns nothing |
| `migration_url` | the owner role; with it the schema is applied to an empty database |
| `data_dir`, `catalog_dir` | the Auftraggeber, firms and frameworks; the catalogue |
| `tokens.coordinator` | the SHA-256 digest (64 hex digits) of the coordinator's bearer token; required outside development mode |
| `tokens.system`, `tokens.subscriber` | development mode only: static tokens for a client system and an event reader |
| `machines.issuer`, `machines.audience`, `machines.jwks_file` | the operator's identity provider, whose signed access tokens (scope `fieldlink:system` or `fieldlink:subscriber`) admit client systems |
| `operator.header`, `operator.name_header` | the headers the operator's sign-in proxy names the coordinator with (`X-Forwarded-User`, `X-Forwarded-Preferred-Username`); with them a coordinator request without the id is refused |
| `blob_dir` | the directory of photos; required outside development mode, where it is `.blobs` |
| `webhooks.allow_hosts` | `host:port` pairs a subscription's address may name although they are not public |
| `smtp.url` | the mail server; required outside development mode, where e-mail otherwise stays in the outbox |
| `dev_public` | let development mode listen beyond loopback |
| `clock` | `real` (default) or `simulated:<RFC 3339>`, the latter in development only |
| `record.signing_key_file`, `record.signing_key_valid_from` | the file of the Ed25519 key that signs bundles and statements (mode 0600, made by `fieldlink record keygen`) and its first day; required outside development mode, which signs with the public development key |
| `record.retired_keys` | keys that signed before, published with their days |
| `acceptance.sample_key` | 64 hex digits that pick the sample; required outside development mode when a framework samples |

`fieldlinkd token` prints a new random token and its digest. A token shorter than
32 characters is never accepted. `fieldlinkd healthcheck` exits 0 when `/readyz`
answers; it is the image's health check.

Logs are JSON on standard output, short lines with `LOG_FORMAT=text`, filtered by
`RUST_LOG`. With `OTEL_EXPORTER_OTLP_ENDPOINT` set, each request is one span over
OTLP/HTTP carrying method, route template and status only. Outbound TLS uses
aws-lc-rs and offers `X25519MLKEM768` first.

The catalogue and frameworks are loaded at startup. The service rechecks site grants when it authorises field work. A fault in any file
stops the start, with every fault of every file printed.

## The interface

[`openapi.json`](openapi.json) is generated from the routes and types that serve
it (`just openapi`), committed, and compared with the service by
`cargo xtask openapi --check`. The service serves it at `/openapi.json`.

- Every route needs `Authorization: Bearer <token>`: the
  coordinator's token, a client system's access token from the operator's
  identity provider (verified against `machines.jwks_file`), or the key of a firm's or a Monteur's link, which reaches only the
  routes under `/api/v1/firm` or `/api/v1/field` and only that firm's or that
  Monteur's jobs. The routes under `/api/v1/offers/{key}` take the key of the
  e-mailed offer instead.
- Every refusal is `application/problem+json` with a stable `code` and a German
  `detail`.
- `GET /api/v1/offers/{key}` never changes anything. Taking or declining is a
  `POST` that must come from the offer's own page (`Sec-Fetch-Site: same-origin`
  or an `Origin` equal to `public_url`).
- Before a package is taken, the e-mail and the offer carry its summary only: job
  type, count, postcodes, streets with counts, prices, the payment term, the
  deadline. Addresses and names follow the take.
- Every change is an event, read at `GET /api/v1/events` as CloudEvents 1.0, with
  its `dataclassification`, `partitionkey` equal to the subject, `correlationid`,
  `authtype` and `authid` (a firm's work names the firm, a named coordinator
  `operator:<id>`), and, about a job or a statement, a `sequence` of ten digits;
  about a job, `data.client_reference` equals the subject. Visit facts are `appointment@1`
  documents (`dataschema` `urn:open-utility-stack:appointment:1`); every other
  type's schema is in [`schemas/events/v1`](../../schemas/events/v1). No event
  carries an address, a name, a serial, a reading, who did the work, or any text
  a person entered.
- `POST /api/v1/erasures` takes an `erasure@1` from a client system, erases the
  household's data from the jobs it names and answers with the Confirmation,
  which also goes to the subscriptions as `de.fieldlink.erasure.confirmed`.
- `POST /mcp` is the agent surface: MCP read tools, each the twin of a `GET`
  operation with its level in `x-mcp`, behind the coordinator's token; the service
  does not start when a tool's level is undeclared.
- A subscription sends the events it matches to an `https` address that is
  public, signed, with ten attempts over three days. Each subscription is sent
  to on its own, so a receiver that does not answer delays nobody else.
- `POST /api/v1/visits/{id}/dispute` and `/resolution` record a customer's
  dispute of a failed visit and its resolution; `visit.failed` goes out again
  each time, and settlement follows the resolved party.
- Acceptance, statements and the record: `POST /api/v1/jobs/{id}/acceptance`,
  `GET|POST /api/v1/acceptances`, `/api/v1/statements` with lines, CSV, the paid
  date and answers to objections, `GET /api/v1/jobs/{id}/record` and its `bundle`;
  the firm reads its own under `/api/v1/firm`. `GET
  /.well-known/fieldlink-keys.json` publishes the signing keys without a
  credential.
- `cargo xtask check-person-view` and the tests hold that nothing on the
  Auftraggeber's side tells who does a job before a visit is closed.
- The firm's office can always free a job: taking an assignment back or ending
  a Monteur's link ends a begun visit as not begun. The coordinator's cancel is
  refused while a visit is open.
- A photo is a baseline JPEG, stored without metadata and without anything
  after the picture's end. A submission is decided by the service: the photos
  are the ones it stored and measured, completeness is the domain's answer under the job's catalogue
  version, and the result is held to
  [`schemas/results`](../../schemas/results) before it is stored. The visit-specific
  URL in the event always returns that receipt, including after rework.
  [Mixed sample inputs and site grants](../../examples/field-work) exercise postal
  and unattended work in one deployment.

The [documentation](https://hupe1980.github.io/fieldlink/docs/api/) describes the
interface, [running the service](https://hupe1980.github.io/fieldlink/docs/running/)
and the road of a job.

## The database

[`schema.sql`](schema.sql) is the whole schema. It is applied to an empty database
and its digest is kept; a database made from another version is refused at start
(`just db-reset`): there are no migrations.

- `job_history` and `event` are append-only: the runtime role is granted `SELECT`
  and `INSERT` on them, and a trigger refuses `UPDATE` and `DELETE` from anyone.
- A state change, its history row and its event are written in one transaction.
- No statement reads the database's clock: every time is bound from the service's.
- Only the SHA-256 of a key is stored: of an offer in `offer_link`, of a
  workspace in `firm_link`, of a Monteur's link in `monteur_link`. The outbox
  (`mail`) holds an e-mail with its link until it is sent or given up, which
  erases the body; in development mode without a mail server it stays.
- A closed visit, a result and a photo that is evidence are final: triggers
  refuse a change from anyone. A delivery is removed only by the purge of what is
  older than 30 days.
- Photos are files under `blob_dir`, named by the digest of their bytes; the
  tables hold the digest.
- A notice, an acceptance, an objection, a statement with its lines, a payment,
  a line objection and its answer are written once: the runtime role may only
  insert them. A sealed statement keeps its canonical document, digest and
  signature; a document that does not match its digest is not served.

## Tests

```console
$ just test-db        # one fresh database per test, in the Docker PostgreSQL
$ just test-release   # also the budgets: 5,400 rows checked in 10 s and imported in 30 s,
                      # a search among 50,000 jobs in 300 ms, a 2 MB photo in 1.5 s
$ just perf           # with 50,000 jobs: acceptances, statements, a 20 MB bundle
                      # and the accept and seal passes within their budgets
```

Without `FIELDLINK_TEST_DATABASE_URL` the database tests say that they were
skipped.

| Module | What it owns |
|---|---|
| `load` | reading and compiling the two directories |
| `jobs` | arrival, state changes with history and events, reading, search |
| `spreadsheet` · `arrivals` | decoding CSV and XLSX under the limits; mapping, check, commit, the error file |
| `packages` · `inbox` | proposing, the call-off, the deadline; what needs a person |
| `mail` · `offers` | the e-mails to a firm; the offer's link, the take, the decline |
| `firm` | the workspace: its link, the firm's jobs and people, Monteur links, assignments |
| `field` · `visits` | the Monteur's day and job; a visit's start and its end as done, as an outcome or as not begun |
| `disputes` | a customer's dispute of a failed visit and its resolution |
| `appointment` | visit facts as `appointment@1` |
| `photos` · `results` | the upload with its checks and measure, who reads a photo; the result document |
| `subscriptions` · `delivery` | subscriptions and their log; queueing, sending, the schedule |
| `acceptance` | the notice, accepting and objecting, rework, the accept pass |
| `statements` | owed items, drafts, the seal pass, the coordinator's and the firm's statements, objections to lines |
| `record` · `keys` | the record of a job, the signed bundle and its export slots; the published keys |
| `erasures` | an `erasure@1` from a client system and its Confirmation |
| `mcp` | the read-only agent surface |
| `play` · `seed` | development mode's road in one call; data for the performance budgets |
| `passes` | what time does: deadlines, forgotten uploads, links that end, acceptance, sealing, mail and deliveries |
| `dev` · `assets` | development mode; the screens from the binary |
| `api` | the shapes of the interface |
