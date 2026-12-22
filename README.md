# fieldlink

**Hand contracted field work to the firms you trust. Every job can say who was
allowed to do it, how we know it was done, and what is owed for it.**

[Documentation](https://hupe1980.github.io/fieldlink/docs/) ·
[Playground](https://hupe1980.github.io/fieldlink/playground/) ·
[crates.io](https://crates.io/crates/fieldlink) ·
[API reference](https://docs.rs/fieldlink-core)

> **Experimental**, pre-1.0. APIs can change. Test with your counterparties before production use.

## Status

The example orders, firms and receiver records are synthetic.
Run the mixed catalogue locally to try five job types with the same service.

fieldlink is a library, a command-line tool, a playground and a service with its
screens. The service is a reference implementation: run it as it is, or
[build your own](https://hupe1980.github.io/fieldlink/docs/build-a-service/) on the same
crates and contracts. It answers all three questions with reasons: „Darf er?“ (may this firm
and this Monteur do the job on this day), „Ist es fertig?“ (is the evidence of
the visit complete and accepted) and „Was ist geschuldet?“ (what the week's
statement owes the firm). A spreadsheet row or API request becomes a job. The service publishes its result
for a receiving system and exports its record for verification.

**What exists**

- A catalogue of job types that its author tests like code, and both questions
  as a Rust library, on the command line and in the browser.
- The service `fieldlinkd` on PostgreSQL. Jobs arrive as JSON documents over REST
  or as a spreadsheet (CSV as Excel writes it, XLSX), checked by the same rules,
  with a dry run and one sentence for every row that is not ready.
- Work requests: an asset register orders exchanges and inspections as the stack's
  `work-request@1` (TMF697), one job per device, and a signed event tells it what
  became of each, with the new device's plate, the readings and the state of the seals.
- Frameworks and packages route work by postcode or by an operator-approved site
  reference. The jobs of one firm are offered to it as a whole by e-mail. The firm takes or declines from a
  link, without an account.
- The firm's workspace: the office opens it from a link, gives each Monteur a
  link and assigns jobs by street and day; a day agreed with the household goes
  to the client as a confirmed appointment, for the whole day, a half day or a
  window. „Darf er?“ is decided for the person and the day.
- Appointments by the job type's policy: deadline-only work has none, a meter
  change may be announced in writing two weeks ahead with an Ersatztermin
  (MsbG § 38) that households take on their page, one place at a time, and a
  telecom provider books its repair window itself, under revisions of its own,
  while the firm only staffs it.
- The household's appointment page: a link the Auftraggeber sends in its own
  letter shows the agreed day at its precision, puts it into the calendar, names
  whom to call, offers the Ersatztermin of a written announcement, and takes a
  wish for other days that whoever books the day sees and answers.
  It shows no name, no address and no meter.
- The visit in a phone's browser, without an install: the Monteur opens an assigned
  job by its reference or scans a meter, with one capture per screen, and „Fertig“ only when the evidence is
  complete. The service decides again when the visit is submitted.
- A cellar without signal: after the start, captures, photos, „Fertig“ and an
  outcome are kept on the phone under the Monteur and sent once the connection
  returns, exactly once; installed, the field app opens without a signal. The
  record keeps the phone's finish time beside the service's receipt.
- Photo checks: sharpness is measured by one function, in the browser before the
  shutter and on the service after the upload, and the service's number counts.
  A stored photo carries no metadata.
- Failed visits: a visit that cannot be done ends with an outcome, a reason and
  the party responsible, and a job type says how many such visits end the job.
  A customer's dispute holds the Fehlfahrt until the coordinator or the client's
  system resolves who was responsible.
- A result document for every job that is submitted or has failed, stored once,
  with a published JSON Schema. The [mixed catalogue](catalog/example-field-work)
  runs meter exchange, fibre repair, energy-system commissioning and site inspection side by side.
  For another inspection or maintenance workflow, define its steps, text fields
  and choices in TOML and select the shared work-report contract. Each job pins
  its intake policy, evidence and receiver contract.
- Acceptance: a submission is the firm's completion notice, and silence accepts
  the job after a window of working days (§ 640 Abs. 2 BGB). The coordinator or
  the client's system accepts earlier, or objects naming defects and the job
  returns to its firm for unpaid rework. A kept photo or a sampled job is marked
  for a look first.
- Weekly statements: every accepted job and every paid failed visit becomes one
  line at the price of the framework in force, and each firm's week is sealed
  after its review days, signed, with its due day. The firm sees its money from
  the submission on and may object to a line. A statement is labelled „keine
  Rechnung, keine Gutschrift“: net amounts, no VAT.
- The record (Akte): per job the three answers with their evidence, as a page and as a
  signed bundle (ZIP) with the photos, the result documents and an offline
  `record.html`. The docs site's verifier page, a single saved HTML file and
  `fieldlink record verify` check a bundle without a network.
- An event for every change (CloudEvents 1.0), read over the interface or sent
  to a subscriber outside as a signed webhook with retries; an OpenAPI document
  generated from the routes. Every event about a job carries the client's
  reference; an agreed day, a visit done or failed and a cancel are published as
  the Open Utility Stack's role contract `appointment@1`, so a receiver reads any
  field-service system the same way. Each event names who acted (`authtype`,
  `authid`) and the command it belongs to (`correlationid`).
- A named coordinator: behind the operator's sign-in proxy (oauth2-proxy,
  Pomerium) the history records the person; an event names only their id.
- Erasure on the client's word: an `erasure@1` takes a household's name, address,
  notes, captures and photos from its jobs, keeps the Gutschriften the law
  requires, and answers with the stack's Confirmation.
- An MCP surface for an operator's assistant: read tools only, each the twin of a
  `GET` operation, behind the coordinator's credential.
- Operations: probes and Prometheus metrics on a listener of their own, JSON logs,
  OTLP traces, and outbound TLS with the post-quantum hybrid `X25519MLKEM768`.
- One container image (`Dockerfile`) with the service and its screens, released
  as `ghcr.io/hupe1980/fieldlink-fieldlinkd` for amd64 and arm64 with an SBOM and
  a signed build provenance (`gh attestation verify`).
- `fieldlinkd check`: the start's own checks of the catalogue and the data directory
  (or one `sites.csv`), offline, with an exit status and a line per fault.

**What does not exist**

- **Starting a visit without a connection.** „Darf er?“ is decided by the
  service at the door; what follows the start works offline.
- **Letters to the customer.** fieldlink writes to no household: the
  Auftraggeber sends the appointment page's link, and a firm records the day it
  agreed or announced by its own means.
- **Invoices.** A statement is no Gutschrift and no invoice: no VAT, no number
  range, no correction of a sealed statement. Payment is recorded by hand.
- **A trusted timestamp.** A bundle is signed by the deployment's key; nothing
  outside proves when.
- **Accounts.** fieldlink keeps no user or password. The coordinator signs in at
  the operator's proxy, firms and Monteure hold a link, and client systems bring
  their identity provider's token.

The threshold for photo sharpness in the sample catalogue is provisional: it is
set to separate the sample pictures.

## Screens

The coordinator's, the firm's and the Monteur's screens, served by `fieldlinkd`. They
use the Open Utility Stack's design, so they look and behave like the stack's other
platforms: its tokens and icons, a status as word, icon and tint, ⌘K for every area
and command, „Rückgängig" instead of „Bist du sicher?". Click a screenshot to see it
in full size.

| A list is checked before anything is stored | A package, and whether the firm may take it | The firm answers on a phone |
|---|---|---|
| <a href="site/static/screenshots/import-check.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/import-check-dark.png"><img src="site/static/screenshots/import-check.png" alt="Import check: 37 of 40 rows are ready; three rows are listed with row, column, value and reason" width="300"></picture></a> | <a href="site/static/screenshots/paket.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/paket-dark.png"><img src="site/static/screenshots/paket.png" alt="A package of 36 meter exchanges by street, with the answer to whether the firm may do it" width="300"></picture></a> | <a href="site/static/screenshots/offer.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/offer-dark.png"><img src="site/static/screenshots/offer.png" alt="The offer on a phone: 36 meter exchanges, the price per job, the payment term, the streets and the answer deadline" width="150"></picture></a> |

| The firm's office assigns streets | and states the day agreed with the household | The Monteur takes the photo | and sees what leaves | The coordinator reads the visit |
|---|---|---|---|---|
| <a href="site/static/screenshots/firm-workspace.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/firm-workspace-dark.png"><img src="site/static/screenshots/firm-workspace.png" alt="The firm's workspace: its jobs by street with the counts of open, assigned, done and failed, and a button to assign a street" width="300"></picture></a> | <a href="site/static/screenshots/firm-assign.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/firm-assign-dark.png"><img src="site/static/screenshots/firm-assign.png" alt="Assigning a street: Jonas Keller, a day, Mit dem Kunden vereinbart ticked with Uhrzeit von 08:00 bis 10:00" width="300"></picture></a> | <a href="site/static/screenshots/einsatz-capture.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/einsatz-capture-dark.png"><img src="site/static/screenshots/einsatz-capture.png" alt="The field app on a phone: the photo of the old meter with a sharpness bar past the mark of the threshold" width="150"></picture></a> | <a href="site/static/screenshots/einsatz-done.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/einsatz-done-dark.png"><img src="site/static/screenshots/einsatz-done.png" alt="The field app on a phone after a finished visit: the numbers, readings, seals and photos that go to the Auftraggeber" width="150"></picture></a> | <a href="site/static/screenshots/job-visit.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/job-visit-dark.png"><img src="site/static/screenshots/job-visit.png" alt="A job's page at its visit: who did it, and each capture with its value and photo" width="300"></picture></a> |

| The Desk accepts or objects | The week's statement is sealed | One page per job answers allowed, done and owed |
|---|---|---|
| <a href="site/static/screenshots/abnahme.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/abnahme-dark.png"><img src="site/static/screenshots/abnahme.png" alt="Abnahme: a job waiting for acceptance with its date and the working days left, and the actions Abnehmen and Mangel melden" width="300"></picture></a> | <a href="site/static/screenshots/statement.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/statement-dark.png"><img src="site/static/screenshots/statement.png" alt="A sealed weekly statement: two lines of 38,50 €, its digest, its signing key and the sentence that it is no invoice" width="300"></picture></a> | <a href="site/static/screenshots/akte.png"><picture><source media="(prefers-color-scheme: dark)" srcset="site/static/screenshots/akte-dark.png"><img src="site/static/screenshots/akte.png" alt="The record of a sealed job: Durfte er?, Erledigt? and Was ist geschuldet?, each answered Ja with its sentence, and the download of the signed file" width="300"></picture></a> |

The screenshots are taken from the running screens by
`SCREENSHOTS=1 npm --prefix web run e2e -- screenshots`.

## Quick start

You need a Rust toolchain. Or skip the install: the
[playground](https://hupe1980.github.io/fieldlink/playground/) runs the same code
in the browser.

```text
git clone https://github.com/hupe1980/fieldlink
cd fieldlink
cargo install --path crates/fieldlink
```

### The two questions

Check the sample catalogue, a meter exchange with its golden tests:

```text
$ fieldlink catalog check catalog/example-msb
Katalog ‚Beispielkatalog Messstellenbetrieb‘ a6321b4347e2: 1 Auftragstyp, 23 Tests bestanden.
```

Ask whether the sample firm and its Monteur may do the job once the firm's entry
in the Installateurverzeichnis has run out:

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2028-01-12 --person  # exit 1
Nein:
Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2027 abgelaufen.
```

Ask whether a visit is complete:

```text
$ fieldlink complete catalog/example-msb --job zaehlerwechsel \
    --facts catalog/example-msb/facts.json --evidence catalog/example-msb/evidence-open.json  # exit 1
Noch nicht fertig:
Alten Zähler ablesen: Die gescannte Zählernummer passt nicht zum Auftrag.
Alten Zähler ablesen: ‚Zählerstand‘ fehlt für Zählwerk 1.8.2.
Neuen Zähler einbauen: ‚Foto des neuen Zählers‘ ist unscharf.
```

The exit status is the verdict: 0 for yes, 1 for no, 2 when there is no answer.

### Rehearse a receiver handoff

From the repository root, check an exchange, a ticket repair, a site inspection and a commissioning result against synthetic
receiver records. The command runs offline with the mixed catalogue.

```sh
fieldlink posting check examples/field-work/receiver-conformance --expect
```

One exchange notification is replayed ten times and counts as one applied action.
Other cases exercise a corrected visit, rejection and missing evidence. With
`--expect`, each case must produce its declared verdict and counts. The
[fixture manifest](examples/field-work/receiver-conformance/manifest.json) shows
which fields each receiver needs.

### The service

With [`just`](https://just.systems), Docker and Node (`just doctor` names what
is missing and how to get it):

```text
just web-install
just dev
```

Or, with Docker alone, the image: `just demo`, and `just demo-down` to forget it.

`just dev` starts PostgreSQL in Docker, builds the WebAssembly module and the
screens and runs `fieldlinkd` in development mode: the sample Stadtwerk, a clock
that can be set, an outbox instead of a mail server, sample photos instead of a
camera and a receiver for webhooks. <http://127.0.0.1:8080/dev> walks one list in
ten steps, from the check of a spreadsheet through the firm's workspace and a
meter exchange on a phone-sized screen to the signed event at the receiver, and
shows the `curl` and `fieldlink` commands for each. From a second terminal:

```text
fieldlink job import examples/field-work/liste.csv --server http://127.0.0.1:8080 --dry-run
```

```text
37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich.
Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf Ziffern. (4814)
Zeile 23, Spalte „Fällig bis“: Das Fälligkeitsdatum ist kein Kalendertag. (31.02.2027)
Zeile 31, Spalte „Auftragsnr.“: Die Auftragsnummer fehlt.
1 Auftrag liegt in 48231; dafür gibt es keinen Rahmenvertrag. Er landet im Eingang.
```

`fieldlink play --until sealed --server http://127.0.0.1:8080` walks a job on to
a sealed statement; `fieldlink record export` and `fieldlink record verify` then
fetch and check its record. `just first-job` times that whole road against a fresh
service.

[Getting started](https://hupe1980.github.io/fieldlink/docs/getting-started/)
goes on from here on both paths.

## The pieces

| Path | What it is |
|---|---|
| [`crates/fieldlink-core`](crates/fieldlink-core) | The library: the catalogue compiler, both decisions, the job document, frameworks and packages, the rules of a visit's end, the photo measure, the result document, acceptance, the weekly statement, the record and its signed bundle. No I/O, no clock, no float. |
| [`crates/fieldlink`](crates/fieldlink) | The `fieldlink` command. |
| [`tools/fieldlink-wasm`](tools/fieldlink-wasm) | The library as a WebAssembly module, for the playground, for the field app and for the verifier page. |
| [`crates/fieldlink-events`](crates/fieldlink-events) | The event types fieldlink sends, with schema, classification and personal data per type, for a receiver to match on; the strict envelope behind a feature. `no_std`. |
| [`crates/fieldlink-service`](crates/fieldlink-service) | What a daemon is built from: configuration, the clock, credentials and link keys, the signing key, refusals, events, idempotency, a store of photos, signed deliveries and the guard of their addresses, the operations listener. |
| [`services/fieldlinkd`](services/fieldlinkd) | The daemon, its schema and its OpenAPI document. |
| [`web`](web) | The screens, three entries of one build: the coordinator's Desk with the firm's workspace and the development pages, the firm's offer page, and the field app for the Monteur's phone. |
| [`catalog/example-field-work`](catalog/example-field-work) · [mixed deployment](examples/field-work) | Five job types, their receiver contracts, scoped site grant, sample orders and a sample work request. |
| [`catalog/example-msb`](catalog/example-msb) | The sample catalogue with its golden tests and sample records. |
| [`examples/musterstadt`](examples/musterstadt) | The sample data directory: an Auftraggeber, a firm with three people, its framework, a list of 40 jobs and drawn sample photos. |
| [`schemas/events/v1`](schemas/events/v1) · [`schemas/contracts`](schemas/contracts) · [samples](tests/contracts) | One closed JSON Schema per event type; the vendored `appointment@1` it publishes visit facts as, `work-request@1` it receives and answers and `erasure@1` it answers, and a sample of each. |
| [Job schema](schemas/jobs/job.v1.json) · [result schemas](schemas/results) | The single-order input contract and the receiver contract for each result shape. |
| [`site`](site) | The documentation, the playground and the verifier page. |

## Development

[`just`](https://just.systems) runs everything; `just` alone lists the recipes.

```text
just ci
```

`just ci` is the bar for a change: formatting, clippy, the purity guard, tests and
doctests, the service's tests against PostgreSQL, rustdoc, the WebAssembly build,
the sample catalogue, the repository guards, native and WebAssembly parity, the
site check with the verifier's policies, the verifier in a browser, the copies
of the stack's design, the screens' checks with their script budgets, and cargo-deny. It
needs the toolchain of `rust-toolchain.toml`, Docker, `zola`, `node` with the
packages of `just web-install`, and `cargo-deny`.

| Recipe | What it does |
|---|---|
| `just doctor` | Names each missing tool with its fix, and whether the database is up. |
| `just dev` | PostgreSQL, the module, the screens and `fieldlinkd` in development mode. |
| `just demo`, `just demo-down` | The image in development mode beside PostgreSQL; stop it and forget its data. |
| `just test-db` | The service's and the CLI's tests, one fresh database per test. |
| `just test-release` | The tests in release mode, with the performance budgets. |
| `just e2e` | Drives the screens in a browser, with a fake camera, against a running `just dev`. |
| `just openapi` | Writes `services/fieldlinkd/openapi.json` from the routes. |
| `just db-reset` | Throws the development database away. |
| `just db-clean` | Drops the databases interrupted test runs left behind. |
| `just site` | Builds the documentation site with the verifier page, its single file and the sample record. |
| `just site-e2e` | Drives the verifier page and its single file in a headless Chromium. |
| `just design` | Compares the copies of the stack's `stack.css` and `Icon.tsx` with the stack's checkout. |
| `just perf` | The release-mode performance budgets of the library and the service. |
| `just first-job` | The road from the sample list to a verified bundle, timed, against a fresh service. |
| `just playground-e2e` | Drives the playground in a headless browser. |

## Part of the Open Utility Stack

fieldlink is the platform for contracted field work in the [Open Utility
Stack](https://hupe1980.github.io/open-utility-stack/), open source for energy, e-mobility
and telco. It speaks the
stack's role contracts (`appointment@1`, `work-request@1`, `erasure@1`), so any system
that speaks them can work beside it or take its place. See the
[platforms](https://hupe1980.github.io/open-utility-stack/docs/platforms/) and the
[contracts](https://hupe1980.github.io/open-utility-stack/docs/contracts/).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). By opening a pull request, you license your
contribution under the [Platform Contributor License Agreement](CLA.md).

## Licence

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the
[MIT license](LICENSE-MIT), at your option.

`fieldlinkd` makes the smaller pictures of photos with
[jpeg-encoder](https://crates.io/crates/jpeg-encoder), whose transform is the
Independent JPEG Group's: this software is based in part on the work of the
Independent JPEG Group.
