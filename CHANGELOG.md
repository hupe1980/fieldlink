# Changelog

All notable changes to fieldlink. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/). Before 1.0 a minor version may break.

## [Unreleased]

## [0.3.0] — 2026-12-04

### Added

- Disputes of a failed visit: `POST /api/v1/visits/{id}/dispute` and
  `/resolution`, for the coordinator and the client's system. `visit.failed` goes
  out again with `disputed: true`, then with the resolved `responsible`. An open
  dispute owes nothing; the resolution decides. A visit on a statement is refused
  (`on-statement`); an erasure takes the note.
- A half day: a firm agrees `{ "half_day": "morning" | "afternoon" }` instead of a
  window; `visit.scheduled` carries `half_day`.
- A coordinator named by the operator's sign-in proxy: with `operator.header`
  (and `operator.name_header`), a coordinator request without the header is
  refused with `401`. The history, acceptances, objections, answers, disputes and
  payments record the person; `GET /api/v1/me` answers `operator`; each history
  entry carries `by`.
- Every event carries `partitionkey` (its subject), `correlationid`,
  `causationid` (an erasure's id), `authtype` and `authid` (CloudEvents Auth
  Context; a firm's and a Monteur's work names the firm).
- `job.accepted` carries `result.done_at`, when the accepted visit ended.
- An operations listener (`ops_listen`, default `127.0.0.1:8081`) with `/livez`,
  `/readyz` and `/metrics`: requests by method, route template and status, and
  `fieldlink_delivery_backlog`.
- OTLP/HTTP traces when `OTEL_EXPORTER_OTLP_ENDPOINT` is set.
- `fieldlinkd healthcheck`, the image's and compose's health check.
- The release publishes `ghcr.io/hupe1980/fieldlink-fieldlinkd` with an SBOM and a
  signed build provenance (`gh attestation verify`).
- `cargo xtask check-boundary` (the published crates name no stack contract) and
  `check-actions` (every action pinned to a commit) in `just guards`.
- `just doctor`, `just demo`, `just demo-down`.

### Changed

- English identifiers, a hard cut: Paket, Akte and Einsatz are `package`, `record`
  and `field` in code, SQL, events, wire fields and commands. Events
  `de.fieldlink.package.offered|taken|unplaced`; `package_id`, `package`,
  `package-unplaced`; OpenAPI schemas `Package*`, `JobRecord`, `Record*`,
  `Field*`; `fieldlink record export|verify|keygen`; bundle format
  `fieldlink-record/1` with `record.json` and `record.html`; configuration
  `[record]` (`FIELDLINK_RECORD_SIGNING_KEY_FILE`,
  `FIELDLINK_RECORD_SIGNING_KEY_VALID_FROM`); `just sample-record`. The docs pages
  are `/docs/packages/`, `/docs/record/` and `/docs/field-app/`. Screen text,
  screen addresses and download file names stay German.
- `sequence` is ten digits, zero-padded, so it sorts as a string.
- The test ping's `subject` is its subscription's id.
- An erasure by a device, a metering point or another reference that outlives the
  person covers only the jobs that arrived up to its `erased_at`.
- The erasure refusals moved from `fieldlink-core` (`explain::erasure_*`) to the
  service, which maps onto `erasure@1`.
- `LOG_FORMAT=json|text` selects the log format, replacing `FIELDLINK_LOG=pretty`.
- TLS runs on aws-lc-rs with `X25519MLKEM768` offered first; `deny.toml` bans
  `ring`.

### Removed

- `/health/live` and `/health/ready` on the public port: the probes are `/livez`
  and `/readyz` on the operations listener.

## [0.2.0] — 2026-12-01

### Added

- Erasure: `POST /api/v1/erasures` takes the Open Utility Stack's `erasure@1` from
  a client system. It finds the household's jobs by reference, serial or asset id,
  cancels the open ones, and removes the name, the address, notes, captures,
  photos and result documents. The Gutschriften stay. The answer is the
  stack's Confirmation (`none-held`, `anonymised` or `retained` with the
  Gutschriften kept eight years), also sent as `de.fieldlink.erasure.confirmed`.
  An erased job shows `erased_at`, and its Akte and results answer `410 erased`.
- `job.cancelled` carries `cancelled_at` and `cancelled_by` of `appointment@1`.
- The subscription pattern `de.fieldlink.erasure.*`.

### Changed

- English API identifiers, a hard cut: `/api/v1/pakete` → `/api/v1/packages`,
  `/api/v1/jobs/{id}/akte` → `/api/v1/jobs/{id}/record`, `/api/v1/einsatz` →
  `/api/v1/field`; the operation ids, tags and the MCP tool `packages` follow,
  and so do the fields `packages` (an import's result), `noticed` (a job
  filter) and `record_href`. Screen text and screen addresses stay German.

## [0.1.0] — 2026-11-30

The first release: from a spreadsheet row or an API request to a sealed weekly
statement and an Akte anyone can verify offline.

### Added

- `fieldlink-core`: the pure domain library. A catalogue of job types tested
  like code, „Darf er?“ and „Ist es fertig?“ with reasons, jobs, frameworks and
  Pakete, visits and failed visits, the photo measure, result documents for four
  job profiles, acceptance, the weekly statement and the signed Akte bundle.
  Built for WebAssembly as well; native and browser answers are the same bytes.
- `fieldlink`: the command. Catalogue checks and golden tests, „Darf er?“ and
  „Ist es fertig?“ from the terminal, sending a list of jobs to a service, the
  offline receiver check, a development walk-through, and Akte export, verify
  and sign.
- `fieldlinkd`: the service on PostgreSQL. Import with a dry run (REST, CSV,
  XLSX), Pakete offered by e-mail, the firm's workspace with assignments by
  street and day, Einsatz in a phone's browser, failed visits with outcome and
  responsible party, acceptance by act or lapse, weekly statements, the Akte, a
  development mode with a simulated clock, and an OpenAPI document generated
  from the routes.
- Events as CloudEvents 1.0, read over the interface or sent as signed webhooks
  (Standard Webhooks) with retries. Every event about a job carries the client's
  reference as `data.client_reference` and `partitionkey`; every envelope its
  `dataclassification`. An agreed day (`visit.scheduled`), a submitted visit, a
  failed visit and a cancelled job are the Open Utility Stack's `appointment@1`
  (`dataschema` `urn:open-utility-stack:appointment:1`); every other type has a
  closed schema under `https://fieldlink.dev/schemas/events/v1/`.
- A firm office can state, while assigning, that the day is agreed with the
  customer, with an optional window; the Auftraggeber is told.
- Client systems authenticate with an access token of the operator's identity
  provider (a JWT per RFC 9068: RS256, ES256 or EdDSA, verified against
  `machines.jwks_file`, scope `fieldlink:system` or `fieldlink:subscriber`); the
  token's `sub` is recorded as who acted. Production refuses static tokens for
  machines; the coordinator keeps a static token.
- An MCP surface for an operator's assistant at `POST /mcp`: six read tools, each
  the twin of a `GET` operation with its level in `x-mcp`, behind the coordinator's
  credential; the service does not start when a tool's level is undeclared.
- One container image (`Dockerfile`, digest-pinned bases, non-root) and an `app`
  profile in `compose.yaml`.
- The screens: the coordinator's Desk, the firm's workspace, the offer page and
  Einsatz, German first with an English translation.
- The docs site with the playground and the offline Akte verifier.

[Unreleased]: https://github.com/hupe1980/fieldlink/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.3.0
[0.2.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.2.0
[0.1.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.1.0
