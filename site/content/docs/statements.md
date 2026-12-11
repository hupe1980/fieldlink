+++
title = "Statements"
description = "What is owed for a job and a failed visit, prices by the framework version of the package, the arithmetic in whole cents, the weekly statement, its sealing, the paid date, the CSV, and why it is no invoice."
weight = 65

[extra]
group = "The service"
+++

## What is owed

An accepted job earns its job type's `accepted` item once
([`[price_for]`](@/docs/catalogue.md#jobs-id-toml)). A failed visit before the
job's first submission earns the `failed-visit` item once when the framework's
`paid_failed_visits` lists its responsible party; the sample pays `customer` and
`client`, not `nobody` or `firm`. A visit after a return earns nothing.

A [disputed](@/docs/visit.md#disputes) visit earns nothing while its dispute is
open. Its resolution names the responsible party that decides, in place of the
outcome's; a line whose week is sealed by then is
[carried](#the-week) to the current one.

Each owed item has a stable key, `job:{id}:accepted` or `visit:{id}:failed-visit`.
The database holds at most one line per key: an item is on one statement ever.

## The price

A job is priced under the framework version its [package](@/docs/packages.md) was
called off with. The service stores each version's terms the first time it runs
with them, so a framework file changed later never reprices an existing job. A
version that is not stored, or stored terms that lack a price, is a refusal, never
a default.

## The arithmetic

Amounts are whole cents. A line's amount is its unit price times its quantity,
rounded once, half up, to the cent; the total is the sum of the lines. Lines are
ordered by date, reference and key. An amount or total above 99.999.999.999,99 € is
refused. No floating point is involved anywhere.

## The week

A line's week is the ISO week (Monday to Sunday, Berlin) of its date: the
acceptance date of a job, the day a failed visit ended. While the week runs, and
for the framework's `review_working_days` after it, the statement is open
(<span lang="de">„vorläufig"</span>): the firm reads it in its workspace with a
<span lang="de">„Warum?"</span> on every line, which names the job, the item, the
unit price, the framework version, the catalogue version and the cause.

A line whose week was already sealed, such as a job accepted late after an
outage, goes on the statement of the current week and says so: „nachgetragen aus
KW 49/2026".

## Sealing

On the first pass of the day after the review days, the seal pass seals the week:
in one transaction it stores the statement, its lines, its canonical document, the
document's SHA-256 digest and an Ed25519 signature over `fieldlink-statement/1`, a
line feed and the document, marks each accepted job `settled` and writes
`de.fieldlink.statement.sealed`. No route seals; the coordinator cannot seal early,
and an objection of the firm does not hold it. A week whose computation is refused
is sealed on no pass and puts one row into Eingang.

A sealed statement never changes: the runtime role may only insert, and every read
re-hashes the stored document and refuses to serve one that does not match. Its
due day is the sealing day plus the framework's `payment_days`. The review and
payment days are those of the firm's newest framework version stored when the week
ended; each line keeps its own job's prices.

{{ <screenshot
  name="statement"
  alt="A sealed statement on the coordinator's screen: week 49/2026 for Elektro Meier GmbH, sealed on 11.12.2026, 2 items, 77,00 €, payable by 25.12.2026. A note says it is no invoice and no Gutschrift. Its digest with a copy button, the key's fingerprint marked as the development key, and a table of two lines, PM-4711 and PM-4712, each Erledigt, accepted on 03.12.2026, 38,50 €, with a Warum? link."
  caption="A sealed statement: its facts, digest and key, and its lines, each with <span lang=\"de\">„Warum?“</span>." /> }}

## The paid date

`POST /api/v1/statements/{id}/paid` with `{ "paid_on": "YYYY-MM-DD" }` records the
day it was paid, once: not before sealing, not after today; the same day again
answers as the first, another day is refused. fieldlink holds no money. The firm's
link stays alive while a statement waits for its paid date and for 14 days after
it is recorded.

## The firm's objection

The firm sees the first 50 lines. „Weitere laden“ shows the next 50. A direct
link to a line opens its details even when it falls beyond the visible rows.

The firm may object to a line, or to the statement for a missing line, with a
reason (`price-wrong`, `party-wrong`, `missing-line`, `other`) and a note,
before and after sealing, at most 20 times per statement. The coordinator answers
once. Objections and answers are kept with the statement and are never part of its
signed document.

## The CSV

`GET /api/v1/statements/{id}/csv` is UTF-8 with a BOM, `;`, CRLF and a decimal
comma, every text cell quoted. A cell that begins with `=`, `+`, `-`, `@`, a tab or a
carriage return is prefixed with an apostrophe, so a spreadsheet takes no formula
from a reference.

## No invoice

Every document by which a service is settled is an invoice, whatever it is called
(`DE-UStG-14-1`), and a Gutschrift between businesses must be an e-invoice. The
weekly statement therefore names the net amounts of the framework and settles
nothing; it says so:

> Diese Abrechnung nennt die Nettobeträge aus dem Rahmenvertrag und ist keine
> Rechnung und keine Gutschrift; abgerechnet wird mit dem Beleg, den Stadtwerke
> Musterstadt gesondert ausstellt.

It shows no VAT and is called „Abrechnung KW 49/2026", never a Gutschrift.
