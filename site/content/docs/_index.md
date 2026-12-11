+++
title = "Documentation"
description = "How to try fieldlink, write and test a job type, run the service and call it from your own system: the catalogue, both questions, jobs, packages, the visit and its result, webhooks, the HTTP interface and the command line."
sort_by = "weight"
template = "docs/section.html"
page_template = "docs/page.html"

# The navigation groups, in reading order. A page names its group with
# `extra.group` in its front matter; `pages` lists the slugs of pages that do
# not, and a page found in neither is listed under `default_group`.
[extra]
default_group = "More"

[[extra.groups]]
name = "Start"
pages = ["getting-started"]

[[extra.groups]]
name = "Concepts"
pages = ["catalogue", "eligibility", "completeness", "golden-tests"]

[[extra.groups]]
name = "The service"
pages = ["frameworks", "job-document", "import", "work-requests", "packages", "field-app", "visit", "photo-checks", "result-document", "acceptance", "statements", "record"]

[[extra.groups]]
name = "Reference"
pages = ["cli", "api", "webhooks", "running", "keys", "sources", "build-a-service"]
+++

fieldlink answers two questions about a contracted job, each with its reasons:
<span lang="de">„Darf er?“</span> (may this firm and this Monteur do the job on
this day) and <span lang="de">„Ist es fertig?“</span> (is the evidence of the
visit complete). Both read a catalogue of job types that its author tests like
code. The service, `fieldlinkd`, takes jobs as documents, as a spreadsheet or from an asset register,
groups them into packages for the contracted firms and offers each package to
its firm. The firm assigns the jobs to its Monteure, a Monteur does the visit with
his phone, and the result leaves for the client's system as a signed event.

## Start from what you want to do

### I want to try it

- [Playground](@/playground.md): edit the sample job type and fill in a visit in
  the browser. Nothing to install.
- [Getting started](@/docs/getting-started.md): five minutes on the command
  line. Check the sample catalogue, break a golden test, ask both questions.
- [Run the service](@/docs/getting-started.md#run-the-service-and-walk-the-first-job):
  `just dev`, then ten steps from a spreadsheet to the result of a meter
  exchange arriving at a receiver.

### I want to write a job type

- [The catalogue](@/docs/catalogue.md): the files of a catalogue, the keys of a
  job type, every compile error and the limits.
- [„Darf er?“](@/docs/eligibility.md): how a firm's and a person's Nachweise
  meet what a job type requires, and the reason given for each that does not.
- [„Ist es fertig?“](@/docs/completeness.md): what each kind of capture needs
  before a visit counts as complete.
- [Golden tests](@/docs/golden-tests.md): state the inputs of a question and
  the answer you expect, so a changed rule shows before a job does.

### I want to hand jobs to firms

- [Firms and frameworks](@/docs/frameworks.md): the Auftraggeber, the firms with
  their Nachweise, and which firm does which job types in which postcodes at what
  price.
- [Importing a list](@/docs/import.md): a spreadsheet becomes jobs, with a check
  that stores nothing and one sentence for every row that is not ready.
- [Work requests](@/docs/work-requests.md): an asset register orders exchanges and
  inspections, and hears of every device what became of it.
- [Packages and offers](@/docs/packages.md): the call-off, the e-mail and the page
  the firm answers from, the deadline.
- [The firm's workspace and the field app](@/docs/field-app.md): the links a
  firm and its Monteure work with, assigning jobs by street and day, and what the
  Monteur's page needs of a phone.
- [The visit](@/docs/visit.md): its start, its submission, the outcomes when the
  work cannot be done, a customer's dispute, attempts and cancel.
- [Photo checks](@/docs/photo-checks.md): what a photo must be, how sharpness is
  measured and why the threshold is provisional.
- [Running the service](@/docs/running.md): configuration, the sign-in proxy,
  development mode, PostgreSQL, probes and metrics.

### I want to check a catalogue in CI

- [The CLI: catalog check](@/docs/cli.md#catalog-check): one command compiles
  the catalogue and runs its golden tests. It exits with 1 on an error or a
  failing test.
- [Exit status](@/docs/cli.md#exit-status): what 0, 1 and 2 mean for each
  command.
- [Golden tests: running](@/docs/golden-tests.md#running): what a failing test
  prints.

### I want to call it from my own program

- [The HTTP interface](@/docs/api.md): the OpenAPI document, credentials,
  refusals, `Idempotency-Key` and the events with their schemas.
- [The job document](@/docs/job-document.md): the JSON a job arrives as, and
  every fault it can have.
- [The result document](@/docs/result-document.md): the JSON a finished job
  leaves as, its digest and its schema.
- [Webhooks](@/docs/webhooks.md): events sent to your address, how to verify
  one, retries, order and which addresses are allowed.
- [The CLI](@/docs/cli.md): `--json` prints each answer as one line with a
  fixed field order, and the exit status is the verdict.
- [Build your own service](@/docs/build-a-service.md): which crate does what, and the
  contracts that let you replace one side.
- From Rust: [compile](@/docs/catalogue.md#from-rust),
  [eligible](@/docs/eligibility.md#from-rust),
  [complete](@/docs/completeness.md#from-rust) and
  [golden::run](@/docs/golden-tests.md#from-rust).

## Words the pages use

What fieldlink prints is German, because a coordinator and a Monteur read it.
The pages keep these terms.

| Term | Meaning |
|---|---|
| Auftragstyp | A job type: one kind of field job, such as a meter exchange. One TOML file in the catalogue. |
| Arbeitsauftrag | A work order: what an asset register asked for at one visit, one line per device. |
| Auftraggeber | The entity that gives the work: a Stadtwerk, a Netzbetreiber (network operator) or a Messstellenbetreiber (metering operator). |
| Nachweis | A dated proof that a firm or a person holds a qualification, such as an entry in the Handwerksrolle. |
| Rahmenvertrag | A framework agreement with a firm: its job types, its postcodes and its prices. |
| Los | A lot: a set of postcodes one firm works in. |
| Paket | A package: a batch of jobs of one type, offered to one firm as a whole. |
| Abruf | The call-off: offering a package to its firm under the framework. |
| Fehlfahrt | A wasted trip: the Monteur came and could not work. |
| Eingang | The coordinator's inbox: what needs a person. |
| Einsatz | The field app: the Monteur's page on his phone, his day and the visit. |
| Akte | The record of a job: allowed, done and owed, with the evidence. |
| Widerspruch | An objection: the firm's to a statement's line, or the customer's dispute of a failed visit. |
| Besuch | A visit: one Monteur at one job on site. |
| Abo | A subscription: events sent to another system's address. |
| Monteur | The fitter who does the job on site. |
| Zählerwechsel | A meter exchange, the sample job type. |
| Zählwerk | A register of a meter. Each has a code such as `1.8.1` and takes its own reading. |
