# Changelog

All notable changes to fieldlink. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/). Before 1.0 a minor version may break.

## [Unreleased]

## [0.8.0] — 2026-12-22

### Changed

- The screens use the Open Utility Stack's design: its `stack.css` and `Icon.tsx`,
  copied whole and compared by `just design`; the stack's colours, type ramp, radii,
  motion and layout (a 232 px rail, a 52 px top bar). fieldlink's `tokens.css` keeps
  only what the stack has no token for. The phone pages read at page sizes.
- A status is its word, the stack's icon and its tint: `critical`, `soon`, `done`,
  `info`, or grey text in a hairline outline. The five shapes are gone, on the docs site
  too.
- The Desk's top bar stays in place: search, ⌘K and the keys sheet are always in reach.
- Pausing and resuming a subscription, removing it and marking a flag seen happen at
  once and offer „Rückgängig" for ten seconds; removing and marking seen send their
  request only when the window closes or the page hides; a reload that overtakes the
  request keeps the item hidden, in the Eingang too. Revoking a Monteur's link and
  discarding a kept visit still ask first. The acceptance question lists the jobs by
  firm; unassigning started jobs lists them.
- A loading view shows nothing for 300 ms before its skeleton.
- The Akte's HTML, the mails and the docs site take the stack's colours.

### Added

- ⌘K or Ctrl K: a palette of every area and command, loaded when first opened. The keys
  sheet holds the scheme (system, light, dark) beside the language.
- `/dev/gallery`: every component in every state, the scheme by `?theme`; axe reads it
  in light, dark and more contrast, and every end-to-end screen under more contrast too.
- Guards: no raw colour, duration or font size outside the tokens files, weights 400
  and 600 only, no letter-spacing, every `aria-label` from the catalogue, no stack
  token redefined, matching stamps; the household page is guarded as a light entry.
- `CLA.md`, `CONTRIBUTING.md` and the pull request template: contributions come under
  the Platform Contributor License Agreement.

## [0.7.0] — 2026-12-16

### Added

- Appointment policies per job type in `[appointment]`, part of the catalogue
  version: `none` (deadline-only work, no household link, no `confirmed` event),
  `agreed` (optionally `window = true`), `notice` (a written announcement
  `lead_days` ahead, 14–90, MsbG § 38) and `client` (the Auftraggeber books the
  appointment itself, as a telecom provider under TKG § 58 Abs. 2; the firm only
  staffs it).
- Written announcements: `POST /api/v1/firm/assignments` takes `announced`, the day
  and an Ersatztermin with a number of places. Refusals `no-appointment`,
  `window-required`, `no-notice`, `too-early`, `same-day`, `range`.
- `POST /api/v1/household/{key}/alternative`: the household takes the Ersatztermin
  until the day before; exactly as many households get it as there are places.
- `PUT /api/v1/jobs/{id}/appointment`: the Auftraggeber states its appointment under
  a revision of its own. A higher revision replaces the day, moves the Monteur's plan,
  closes the household's wish and publishes one `confirmed` event; the same revision
  again changes nothing; a lower or conflicting one is `409` `conflict`. The firm's
  agreement or announcement of such a day is refused as `client-owned`.
- The Desk confirms the client's appointment in one step, prefilled from the
  household's wish. The firm's assign sheet offers the bases the jobs' policy
  allows; the household page offers the Ersatztermin and says who books the day.
- `policy` on `Job` and `FirmJob`, `FirmJob.alternative_places`; `basis`,
  `alternative` and `revision` on `AgreedAppointment`; `alternative` (`free`, `gone`,
  `taken`, never the number of places) and `client_owned` on the household page.

### Changed

- Breaking: every job type needs an `[appointment]` table. The example catalogues
  give `zaehlerwechsel` and `turnuswechsel` `notice`, `telco-repair` `client` with a
  window and `site-inspection` `none`; both catalogue versions change.
- `de.fieldlink.visit.scheduled` carries `basis`, and `alternative` or `revision`, in
  its `de.fieldlink` extension; `firm` is null before a firm has the job.
- An event a household causes carries `authtype` `unauthenticated` and no `authid`.

### Fixed

- The done summary of a repair, commissioning or inspection lists its own captures,
  not a meter's devices.
- A late answer to „Fertig" no longer pulls a Monteur back from another screen.

## [0.6.0] — 2026-12-12

### Changed

- `POST /api/v1/workOrder` follows the stack's REF-4: the `client_reference` is the
  only idempotency key, for as long as the work order exists. Another content under a
  known reference is `422` `idempotency-mismatch` (was `409` `conflict`), also when a
  line's job reference came through another door. A repetition is `200` with the work
  order as it is now, with or without `Idempotency-Key`; the 24-hour key store no
  longer replays a stale `201` there.
- The image is published for `linux/amd64` and `linux/arm64`, each built natively,
  under one tag whose index carries the signed attestation.
- A faulty `sites.csv` names every faulty row (the first 20, then a count), not only
  the first, at start and in the log.

### Added

- `fieldlinkd check`: the start's own checks of the catalogue and the data
  directory, offline, with no database; `--sites <file>` checks one generated
  `sites.csv`. Exit `0`, or `1` with a line per fault.
- The problem code `reference-mismatch` (`400`): a work order's `Idempotency-Key`
  names another reference than its `client_reference`.

## [0.5.0] — 2026-12-11

### Added

- `POST /api/v1/workOrder` takes the stack's `work-request@1` (TMF697) from an
  asset register: one request per visit, a job per device, all of them or none.
  `GET /api/v1/workOrder/{id}` returns its newest state.
- `de.fieldlink.work-order.changed` (`work-request@1`) for every change of a
  line. A completed line carries the removed and the installed device with plate,
  readings and seals, and the photos' digests.
  An erasure takes readings and evidence out of the stored events too.
- `work-requests.toml` and `sites.csv` in the data directory: which job type does
  requested work, and the addresses of sites whose register keeps none.
- Requested visits of one plan and month join one proposed package; a package has
  `plan`.
- The job type profile `device-work.v1`, the sample job type `turnuswechsel`, and
  the captures `new.number`, `new.approval` and `new.marking_year`, which fill
  `new_device.plate` of `device-change.v1`.
- `install` on a job: what to install, shown on the Desk, to the firm and to the
  Monteur, and importable as a column („Einzubauen“).
- The Desk shows a job's work order and the other devices of the visit, and offers
  „Arbeitsaufträge“ as an area of a subscription.

### Changed

- **Breaking:** a client system's token needs the header `typ` `at+jwt` or
  `application/at+jwt` (RFC 9068 § 4). `JWT` and no `typ` are refused, since an ID
  token carries them.
- **Breaking:** `erasure.confirmed` names the Confirmation's own schema,
  `urn:open-utility-stack:erasure:1:confirmation`, as `dataschema`.
- `work-report.v1` admits every outcome of a failed visit.
- An `Idempotency-Key` may hold spaces, not at its ends.
- `cloudevents-kit` 0.2, `metering` 0.36.

### Fixed

- `lettre` 0.11.26 (RUSTSEC-2026-0665 to RUSTSEC-2026-0669).

## [0.4.0] — 2026-12-07

### Added

- `fieldlink-events`, published: the event types fieldlink sends as constants
  with schema, classification and personal data, `no_std` without dependencies;
  with `envelope`, a strict builder and `open_as` on cloudevents-kit.
- `fieldlink-service` is published, with `examples/minimal.rs`.
- `de.fieldlink.visit.cancelled`: an agreed day called off with its job, as
  `appointment@1` `cancelled` with the agreed day and the slot that was agreed.
- Subscriptions take CloudEvents Subscriptions API filters (`exact`, `prefix`,
  `suffix`, `all`, `any`, `not`, `sql`), at most 10 and 4 KiB. A filter that
  cannot be evaluated is refused at `/filters/{i}` with a sentence. The Desk
  makes them from areas („Termine“ selects every `appointment@1` fact by its
  `dataschema`), or takes „Eigener Filter“ as JSON.
- Secrets from files: `FIELDLINK_<NAME>_FILE` for the database and migration
  URLs, the mail server, the sample key and the tokens.
- Each stored event keeps its `dataschema`, classification and data category.
- The household's appointment page at `/t/<key>`: the agreed day at its
  precision, an iCalendar entry, the Auftraggeber's contact and a wish for one to
  three other days, in the Auftraggeber's `anrede`. `POST
  /api/v1/jobs/{id}/household-link` makes the link; the firm's workspace and the
  Desk show an open wish, and agreeing a day closes it.
- The firm's street overview counts the households that wish for another day
  (`FirmStreet.wishes`).
- `phone` in `auftraggeber.toml`, shown on the household's page.
- The refusal `rate-limited` (429), and the history cause `day-requested` by the
  household.
- The field app works without a connection after a visit's start: photos are
  measured and kept on the phone, „Fertig“ and an outcome wait there under the
  Monteur and are sent once the connection returns. Installed, it opens without
  a signal from a service worker that keeps only its own files.
- `finished_at` on a submission and an outcome: the phone's finish time, checked
  against the start and the service's clock, kept beside `ended_at` in the
  result document, on the Desk and in the firm's workspace.
- `FieldHome.monteur`, the Monteur's id, the same for each of his links.
- The firm's workspace shows an open visit with its start and the phone's last
  contact (`FirmJob.visit`).

### Changed

- **Breaking:** a submission is judged for eligibility on the day its visit
  began, not the day it arrives.
- `appointment@1` `on` of `job.submitted` and `visit.failed` is the day the
  visit was finished by the phone, not the day the service received it.
- A photo whose stored bytes the capture already holds is answered `200` with
  that photo instead of being stored as another upload.
- **Breaking:** `de.fieldlink.job.cancelled` has its own schema (`job_id`,
  `reason`, `cancelled_at`, `cancelled_by`, `appointment_called_off`) instead of
  `appointment@1`; the call-off of an agreed day is `visit.cancelled`.
- **Breaking:** a subscription's `patterns` is `filters`.
- `erasure.confirmed` names `urn:open-utility-stack:erasure:1` as `dataschema`:
  CloudEvents allows no fragment there. Its data still validates against
  `#/$defs/Confirmation`.
- An envelope is built when the event is appended, so an attribute the
  CloudEvents rules refuse fails that command, never a reader or a delivery.
- A client's reference with a Unicode noncharacter is refused at intake with
  `422`, as a control character is: CloudEvents forbids both in `subject`.
- An erasure is read by cloudevents-kit: a non-absolute `source`, a fragment in
  `dataschema` or a reference with a control character or noncharacter is
  refused with `422`.
- `metering` 0.32.

### Fixed

- `serde_json` 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650).
- The offer page drew the brand mark at the full width of the screen: its size
  was in the Desk's style sheet only.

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

[Unreleased]: https://github.com/hupe1980/fieldlink/compare/v0.8.0...HEAD
[0.8.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.8.0
[0.7.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.7.0
[0.6.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.6.0
[0.5.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.5.0
[0.4.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.4.0
[0.3.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.3.0
[0.2.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.2.0
[0.1.0]: https://github.com/hupe1980/fieldlink/releases/tag/v0.1.0
