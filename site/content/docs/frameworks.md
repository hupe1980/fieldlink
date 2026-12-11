+++
title = "Firms and frameworks"
description = "The data directory: the Auftraggeber, the firms with their people and Nachweise, and the frameworks with lots, prices, the acceptance window, the sample, the statement and the answer deadline."
weight = 54

[extra]
group = "The service"
head_title = "Firms and frameworks: the data directory"
+++

A utility does not hire a craft firm job by job. It signs a **Rahmenvertrag**, a
framework agreement: which kinds of job the firm does, in which area, at what
price per job. The area is cut into **Lose** (lots), sets of postcodes, and a
postcode belongs to one firm. A job that arrives is therefore not assigned by a
person. Its job type and postcode name the firm for postal work. A site-reference job uses an operator-approved grant and a matching framework.

The service reads all of this from a directory of TOML files, the data directory
(`data_dir`). The sample is
[`examples/musterstadt`](https://github.com/hupe1980/fieldlink/tree/main/examples/musterstadt).

```text
auftraggeber.toml          who gives the work
firms/<id>.toml            one firm with its Nachweise and its people
frameworks/<id>.toml       what that firm has agreed to do; the stem is the firm's id
site-authority.json        optional: who may ask for work at a site reference
work-requests.toml         optional: which job type does requested work
sites.csv                  optional: the addresses of an asset register's sites
```

Only `.toml` files are content. One anywhere else is an error
(`unexpected-file`); other files beside them, such as a sample list, are ignored.
Unknown keys are errors. The last two are described with
[work requests](@/docs/work-requests.md#setting-it-up).

## auftraggeber.toml

The Auftraggeber is the legal entity that gives the work: a Stadtwerk, a
Netzbetreiber, a Messstellenbetreiber. One service works for one Auftraggeber.

```toml
id           = "stadtwerke-musterstadt"
name         = "Stadtwerke Musterstadt"
bundesland   = "NW"
sender_name  = "Stadtwerke Musterstadt, Messwesen"
sender_email = "messwesen@stadtwerke-musterstadt.example"
anrede       = "sie"                       # sie | du, for customer text
phone        = "0800 1234 560"             # shown on the household's appointment page
```

| Key | Meaning |
|---|---|
| `id` | Names the tenant in the `source` of every [event](@/docs/api.md#events). |
| `name` | Shown on the offer and in its e-mail. |
| `bundesland` | The federal state by its two-letter code (`NW`, `BY`, …). Its public holidays are not working days when an answer deadline is counted. |
| `sender_name`, `sender_email` | The sender of e-mail; the e-mail address is also the contact on the [household's page](@/docs/household.md). |
| `anrede` | How customers are addressed, `sie` (the default) or `du`. |
| `phone` | Optional. The number a household calls about its appointment: digits, spaces and `+-/()`, 4 to 20 digits. |

## firms/&lt;id&gt;.toml

A **Nachweis** is a dated proof that a firm or a person holds a qualification:
the firm's entry in the Handwerksrolle (the register of craft businesses) or in a
Netzbetreiber's Installateurverzeichnis (its list of admitted installers), a
Monteur's standing as Elektrofachkraft (qualified electrician). The
[catalogue](@/docs/catalogue.md#catalog-toml) declares the kinds; a firm's file
holds the records.

```toml
name  = "Elektro Meier GmbH"

[[nachweis]]
kind       = "handwerksrolle"
issuer     = "HWK Münster"
valid_from = 2019-03-01
scopes     = ["elektrotechniker"]
review     = { by = "s.schmidt", on = 2026-11-02 }

[[nachweis]]
kind        = "installateurverzeichnis"
issuer      = "Stadtwerke Musterstadt Netz"
valid_from  = 2024-01-01
valid_until = 2027-12-31
review      = { by = "s.schmidt", on = 2026-11-02 }

[[person]]
id   = "kemal-aydin"
name = "Kemal Aydın"
  [[person.nachweis]]
  kind       = "elektrofachkraft"
  issuer     = "Elektro Meier GmbH"
  valid_from = 2025-06-01
  scopes     = ["niederspannung"]
  review     = { by = "s.schmidt", on = 2026-11-02 }
```

A person has an `id`, an [id](@/docs/catalogue.md#limits) of at most 40
characters that is unique in the firm: it is how a visit and a result name the
person. A record has the fields of the
[parties file](@/docs/eligibility.md#the-records), with TOML dates. Its `kind`
must be one the catalogue declares for a firm, or under `[[person]]` for a person.
A record without `review` is stored and never counts: see
[the rule](@/docs/eligibility.md#the-rule).

## frameworks/&lt;id&gt;.toml

```toml
email        = "auftrag@elektro-meier.example"
jobs         = ["zaehlerwechsel"]
answer_within_working_days = 5

acceptance_working_days = 10
sample_percent          = 5

paid_failed_visits  = ["customer", "client"]
statement           = "weekly"
review_working_days = 4
payment_days        = 14

[[lot]]
id        = "innenstadt"
postcodes = ["48143-48149", "48151"]

[prices.zaehlerwechsel]
done        = "38.50"
wasted-trip = "12.00"
```

| Key | Meaning |
|---|---|
| `email` | Where offers are sent. |
| `jobs` | The job types the firm does, each one of the catalogue. |
| `answer_within_working_days` | How long the firm has to answer an offer: 1 to 30 working days. |
| `acceptance_working_days` | How long silence takes to accept a submitted job: 1 to 15 working days of the Auftraggeber's Bundesland, counted from the day of submission. More could exceed 30 days, which only an express agreement allows (`DE-BGB-271a-3`); the compiler refuses it. See [acceptance](@/docs/acceptance.md). |
| `sample_percent` | The share of submitted jobs a person is asked to look at: 0 to 20, default 0. See [the sample](@/docs/acceptance.md#marks-and-the-sample). |
| `paid_failed_visits` | Whose failed visits earn the job type's failed-visit item: a list of `customer`, `client`, `nobody`, `firm`, each once; it may be empty. |
| `statement` | The rhythm of [statements](@/docs/statements.md): `weekly`, the only one. |
| `review_working_days` | How long the firm reads a week's statement before it is sealed: 1 to 10 working days. |
| `payment_days` | Calendar days from the sealing day to the due day: 1 to 30. The offer says „Zahlung 14 Tage nach der Wochenabrechnung". |
| `[[lot]]` | A lot: an `id` and its `postcodes`, each five digits or a range `from-to` that includes both ends. At least one lot. |
| `[prices.<job type>]` | The unit price in euros of each price item of the job type. |

A job type names its **price items** in `prices` of its
[file](@/docs/catalogue.md#jobs-id-toml): what can be owed for one job. The sample
has `done`, a finished job, and `wasted-trip`, a **Fehlfahrt**: the Monteur came
and could not work. A framework states a price for every item of every job type
it lists, and for nothing else. A price is digits with at most two after a dot,
written as text or as a number; it is never a float.

A framework's content has a version, `sha256:` and 64 hex digits; every key above
is part of it. Every [package](@/docs/packages.md) records the version it was called
off under, and the service stores each version's terms when it first runs with
them: a job is priced as its package said, however the file changes later.

## Which firm does a job

A job is **covered** when a framework lists its job type and one of the
framework's lots holds its postcode. The job then carries that firm and lot. A job
no framework covers is stored without a firm and waits in the
[Eingang](@/docs/packages.md#eingang).

No postcode may lie in two lots, of one firm or of two, so the question has one
answer. `GET /api/v1/jobs/{id}/why` and
[`fieldlink job why`](@/docs/cli.md#job-why) give it for a stored job.

## Site-reference grants

The operator manages `site-authority.json` in the data directory. Each grant names the
client, site reference, job type, allowed assets, permitted framework and lot, and
the physical location label for the field team. It includes an active flag and a
date interval. See the [mixed sample](https://github.com/hupe1980/fieldlink/tree/main/examples/field-work).

The service requires one applicable grant and checks the firm's eligibility.
It pins the grant digest at intake and rechecks current authority before disclosure,
assignment and work. Withdrawing or changing a grant blocks a stale authorisation.

## What stops the start

The service loads the catalogue and frameworks at startup. A
fault in any file stops the start, and every fault of every file is printed as
`file:line:column: sentence [code]`. A data directory with an unknown state, a
deadline of 0 days, a postcode in two ranges and a missing price:

```text
data/auftraggeber.toml:3:16: Das Bundesland ‚XX‘ gibt es nicht: erwartet wird ein Kürzel wie NW oder BY. [unknown-bundesland]
data/frameworks/elektro-meier.toml:5:30: Der Wert von ‚answer_within_working_days‘ liegt nicht zwischen 1 und 30. [out-of-range]
data/frameworks/elektro-meier.toml:9:29: Die Postleitzahlen ‚48145‘ gehören schon zum Los ‚innenstadt‘ der Firma ‚elektro-meier‘. [overlapping-lots]
data/frameworks/elektro-meier.toml:11:1: Für die Preisposition ‚wasted-trip‘ des Auftragstyps ‚zaehlerwechsel‘ fehlt der Preis. [missing-price]
```

The start also stops when the catalogue has a compile error or one of its
[golden tests](@/docs/golden-tests.md) fails.

The files share the catalogue's
[compile errors](@/docs/catalogue.md#compile-errors) and
[limits](@/docs/catalogue.md#limits) (`unknown-key`, `missing-key`, `wrong-type`,
`invalid-id`, `duplicate-id`, `empty`, `unknown-job`, `unknown-nachweis`,
`wrong-subject`, `limit-file-size`, `limit-records`, `limit-text`). These are
their own:

| Code | Sentence |
|---|---|
| `unexpected-file` | Die Datei gehört nicht an diese Stelle eines Datenverzeichnisses. |
| `unknown-bundesland` | Das Bundesland ‚…‘ gibt es nicht: erwartet wird ein Kürzel wie NW oder BY. |
| `unknown-anrede` | Die Anrede ‚…‘ gibt es nicht. |
| `invalid-email` | ‚…‘ ist keine E-Mail-Adresse. |
| `invalid-validity` | Der Nachweis ‚…‘ endet vor seinem Beginn. |
| `unknown-firm` | Für die Firma ‚…‘ gibt es keine Datei unter firms. |
| `out-of-range` | Der Wert von ‚…‘ liegt nicht zwischen 1 und 30. |
| `invalid-postcode-range` | ‚…‘ ist kein Postleitzahlenbereich: fünf Ziffern oder von-bis wie 48143-48149. |
| `overlapping-lots` | Die Postleitzahlen ‚…‘ gehören schon zum Los ‚…‘ der Firma ‚…‘. |
| `unlisted-job` | Der Auftragstyp ‚…‘ steht nicht unter jobs. |
| `unknown-price-item` | Die Preisposition ‚…‘ hat der Auftragstyp nicht. |
| `missing-price` | Für die Preisposition ‚…‘ des Auftragstyps ‚…‘ fehlt der Preis. |
| `invalid-price` | ‚…‘ ist kein Preis: Ziffern mit höchstens zwei Nachkommastellen wie 38.50. |

A change to a file takes effect at the next start.
