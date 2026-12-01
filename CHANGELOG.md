# Changelog

All notable changes to fieldlink. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/). Before 1.0 a minor version may break.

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

[0.2.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.2.0
[0.1.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.1.0
