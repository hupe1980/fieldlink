+++
title = "The job document"
description = "The JSON a job arrives as: its fields, a day versus an instant, registers with OBIS code and unit, validation and every fault code."
weight = 55

[extra]
group = "The service"
head_title = "The job document: fields, dates, registers and faults"
+++

A job arrives as one JSON document, sent by a client system or read from a row of
a [spreadsheet](@/docs/import.md) or a line of a
[work request](@/docs/work-requests.md). All meet the same rules: a row or a line is
turned into this document and then checked as one. The service resolves `type` before checking the job.
For a site-routed job, supply `site_ref` and the authorised assets. An operator grants
the client, job type, framework, site and assets in `site-authority.json` and sets its
validity and field-readable location. A missing or ambiguous grant leaves the job
unplaced. A repair at a postal address can omit the customer and meter inputs.

The single-job schema contains the definitions needed for offline validation. It
describes one element of the import request’s `documents` array. The catalogue
and intake date determine whether the service can accept that job.
[Download the input schema](../../schemas/jobs/job.v1.json).

```json
{ "type": "zaehlerwechsel",
  "reference": "SAP-000815",
  "assets": ["DE0001234567890000000000000012345"],
  "not_before": "2026-12-01",
  "due": "2027-01-31T16:00:00+01:00",
  "site": { "street": "Wiesengrund", "house_number": "2", "addition": "Hinterhaus",
            "postcode": "48151", "town": "Musterstadt" },
  "customer": { "name": "O. Ostermann" },
  "device": { "serial": "1ESY1160999001" },
  "registers": [{ "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.2", "unit": "kWh" }],
  "facts": [] }
```

## Fields

| Field | | Meaning |
|---|---|---|
| `type` | required | The id of a job type of the [catalogue](@/docs/catalogue.md). |
| `reference` | required | The client's own number for the job, 1 to 200 characters. It is the job's key and is kept byte for byte. |
| `assets` | address-work and authorised-site profiles | Up to 20 identifiers of the client's, such as a Messlokation or Marktlokation (the ids of a metering point and of a supply point). Kept byte for byte. |
| `not_before` | | The earliest [moment](#a-day-or-an-instant) the work may be done. |
| `due` | required | The moment by which the work must be done. |
| `site.street`, `site.town` | postal profiles | At most 120 characters each. |
| `site.house_number` | postal profiles | At most 20 characters. |
| `site.addition` | | What follows the house number, such as a staircase. At most 20 characters. |
| `site.postcode` | postal profiles | Exactly five digits. |
| `site_ref` | authorised-site profile | Site identifier scoped by the operator. |
| `customer.name` | `meter-address.v1` | At most 200 characters. |
| `device.serial` | | The serial of the meter the job is about. Required when the job type compares a scan with it (`expect = "device.serial"`). |
| `registers` | | The meter's [registers](#registers), at most 16. |
| `install` | | What to install, such as a class or a model, at most 200 characters. The firm and the Monteur see it as written. |
| `facts` | | Visit facts known in advance. Each must be one a signature of the job type names in `unless`, such as `nobody-present`. |

An absent key, `null` and an empty string all say nothing. An unknown field is a
fault, so a misspelled key never silently drops a value. Text a person reads may
not contain control characters such as a line break.

## A day or an instant

`not_before` and `due` each take a calendar day, `2027-01-31`, or an RFC 3339
instant with `Z` or an offset, `2027-01-31T16:00:00+01:00`.

- A day as `due` means its end in Europe/Berlin; as `not_before` its start.
- An instant falls on the calendar day it has in Europe/Berlin:
  `2027-01-31T23:30:00Z` is half past midnight on 1 February there. That day is
  the job's **due day**, the day [„Darf er?“](@/docs/eligibility.md) is asked
  for.
- `not_before` must not lie after `due`. Two instants are compared exactly; with
  a day on either side the days are compared.
- `due` must not lie before today, the service's day in Europe/Berlin.

The value is stored as it was written.

## Registers

A **Zählwerk** (register) is one counter of a meter, and each takes its own
reading. A register has a `code` and a `unit`:

- `code` is the register's OBIS code, the standard numbering of what a meter
  counts: `1.8.0` is energy drawn from the grid in total, `1.8.1` and `1.8.2` the
  same in tariff 1 and 2, `2.8.0` energy fed in. A code is 1 to 20 characters of
  digits and `. : * -`, and each code is named once.
- `unit` is `kWh` or `m3`.

A document without `registers`, or with an empty list, gets the registers its job
type states under [`[[register]]`](@/docs/catalogue.md#jobs-id-toml); the
sample job type states `1.8.0` in `kWh`. A document's own registers win. If the
job type reads each register and neither names one, the document is refused with
`registers-required`.

## Sending documents

`POST /api/v1/jobs` takes up to 1,000 documents in a request of at most 5 MB.
Both [roles](@/docs/api.md#credentials-and-roles) may send. With `?dry_run=true`
every document is checked and nothing is stored. The answer is the same shape
either way; this is the dry run of the document above and one with five
mistakes:

```json
{
  "dry_run": true,
  "summary": { "ready": 1, "created": 0, "existing": 0, "conflict": 0, "refused": 1, "uncovered": 0 },
  "rows": [
    { "index": 1, "reference": "SAP-000816", "outcome": "refused", "covered": false,
      "faults": [
        { "field": "/due", "code": "invalid-date",
          "sentence": "Das Fälligkeitsdatum ist kein Kalendertag." },
        { "field": "/site/postcode", "code": "invalid-postcode",
          "sentence": "Die Postleitzahl hat fünf Ziffern." },
        { "field": "/registers/0/unit", "code": "missing-unit",
          "sentence": "Dem Zählwerk ‚1.8.1‘ fehlt die Einheit: kWh oder m3." },
        { "field": "/device/serial", "code": "serial-required",
          "sentence": "Der Auftragstyp vergleicht die gescannte Zählernummer, der Auftrag nennt aber keine." },
        { "field": "/colour", "code": "unknown-field",
          "sentence": "Das Feld ‚colour‘ ist nicht vorgesehen." }
      ] }
  ],
  "uncovered": []
}
```

`rows` lists only what needs attention, at most 500 entries; `index` is the
document's position in the request, from 0. One document with a fault does not
hold back the others. `summary.uncovered` counts the ready or created jobs
[no framework covers](@/docs/frameworks.md#which-firm-does-a-job), and
`uncovered` names their postcodes.

| `outcome` | Meaning |
|---|---|
| `ready` | A dry run found no fault; the document would become a job. |
| `created` | The document is a job. |
| `existing` | A job with this reference and the same content is stored. Nothing changes. |
| `conflict` | A job with this reference is stored with other content. The stored job stays as it is. |
| `refused` | The document has faults. |

**A reference is sent once.** The service keeps a digest of each job's content, so
sending a document again is safe: the same content is `existing`, whatever the
order of its keys and whether or not it wrote out an empty list. The same request
sent again after the first has created its job answers:

```json
{"summary":{"ready":0,"created":0,"existing":1,"conflict":0,"refused":1,"uncovered":0},"rows":[{"index":0,"reference":"SAP-000815","outcome":"existing"},{"index":1,"reference":"SAP-000816","outcome":"refused"}]}
```

(The entries are shortened to three fields.) A job is not changed by sending its
document again with other content; it can be
[cancelled](#the-states-of-a-job).

## Faults

Every fault of a document is reported at once, in the order of the fields above,
each with the JSON pointer of its field, a code and a German sentence. At most 50
faults are listed for one document.

| Code | Sentence |
|---|---|
| `missing` | Die Auftragsnummer fehlt. |
| `wrong-type` | Die Adresse hat nicht die erwartete Form. |
| `unknown-job-type` | Den Auftragstyp ‚…‘ gibt es nicht. |
| `invalid-reference` | Die Auftragsnummer hat 1 bis 200 Zeichen, ohne Steuerzeichen und ohne ungültige Unicode-Zeichen. |
| `invalid-postcode` | Die Postleitzahl hat fünf Ziffern. |
| `invalid-date` | Das Fälligkeitsdatum ist kein Kalendertag. |
| `window-inverted` | Der früheste Tag liegt nach dem Fälligkeitsdatum. |
| `due-in-the-past` | Das Fälligkeitsdatum liegt in der Vergangenheit. |
| `invalid-register` | Die Kennzahl eines Zählwerks besteht aus 1 bis 20 Ziffern und den Zeichen . : * und -. |
| | Die Einheit eines Zählwerks ist kWh oder m3. |
| `duplicate-register` | Das Zählwerk ‚…‘ ist doppelt genannt. |
| `missing-unit` | Dem Zählwerk ‚…‘ fehlt die Einheit: kWh oder m3. |
| `registers-required` | Der Auftragstyp verlangt einen Zählerstand je Zählwerk, der Auftrag nennt aber kein Zählwerk. |
| `serial-required` | Der Auftragstyp vergleicht die gescannte Zählernummer, der Auftrag nennt aber keine. |
| `unknown-fact` | Die Angabe ‚…‘ gibt es nicht. |
| `invalid-text` | Der Name des Kunden enthält ein Steuerzeichen, etwa einen Zeilenumbruch. |
| `too-long` | Die Straße hat höchstens 120 Zeichen. |
| | Ein Auftrag nennt höchstens 20 Mess- oder Marktlokationen. |
| `unknown-field` | Das Feld ‚…‘ ist nicht vorgesehen. |
| `duplicate-reference-in-file` | Die Auftragsnummer kommt in dieser Datei mehrfach vor. |
| `conflict` | Die Auftragsnummer gibt es schon mit anderem Inhalt. Der gespeicherte Auftrag bleibt unverändert. |

Of two documents with one reference in a request or a file, the first is the job
and the second has `duplicate-reference-in-file`. A spreadsheet row can have
three more, described with the [import](@/docs/import.md#the-error-list).

## The states of a job

| State | Label | Meaning |
|---|---|---|
| `created` | Angelegt | Arrived and stored. |
| `offered` | Abgerufen | Its [package](@/docs/packages.md) is called off to a firm. |
| `placed` | Vergeben | The firm has taken the package. |
| `unplaced` | Offen | The firm cannot take it, or did not answer in time. |
| `cancelled` | Storniert | Cancelled by the client. |
| `submitted` | Eingereicht | A [visit](@/docs/visit.md#a-visit-that-is-done) was submitted complete; it waits for [acceptance](@/docs/acceptance.md). |
| `failed` | Gescheitert | The last allowed visit failed, or a finding ended the job. |
| `accepted` | Abgenommen | Accepted, by silence or by act. |
| `settled` | Abgerechnet | On a sealed [statement](@/docs/statements.md). |

`POST /api/v1/jobs/{id}/cancel` with `{ "reason": "…" }` cancels a job from every
state but `cancelled`. The job does not count in its package.

`GET /api/v1/jobs/{id}` returns a job with its document as it is stored, the
version of the catalogue it was checked under, and its history: one entry for
every change of state and every agreed day, dispute and acknowledgement, with the
time, the cause and `by`, who did it: `{"kind": "coordinator", "name": …}` (the
name only behind the operator's
[sign-in proxy](@/docs/api.md#a-named-coordinator)), `{"kind": "system"}`,
`{"kind": "firm", "firm": …}` or `{"kind": "pass"}` for the service's clock.

## From Rust

```rust
use fieldlink_core::job::validate;
use fieldlink_core::{Date, JobDocument, SourceFile, compile};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = |path: &str, text: &str| SourceFile { path: path.into(), text: text.into() };
    let catalog = compile(&[
        file("catalog.toml", "[catalogue]\nname = \"Beispiel\"\n"),
        file("jobs/zaehlerwechsel.toml", r#"
            name      = "Zählerwechsel Strom"
            result    = "device-change.v1"
            prices    = ["done"]
            retention = "messgeraet-5"
            appointment = { policy = "agreed" }
            price_for = { accepted = "done" }

            [[step]]
            id    = "exchange"
            label = "Zähler wechseln"

            [[step.capture]]
            id    = "old-serial"
            kind  = "scan"
            label = "Nummer des alten Zählers"
            fills = "old.serial"

            [[step.capture]]
            id    = "old-reading"
            kind  = "reading"
            label = "Stand des alten Zählers"
            per   = "register"
            fills = "old.readings"

            [[step.capture]]
            id    = "new-serial"
            kind  = "scan"
            label = "Nummer des neuen Zählers"
            fills = "new.serial"

            [[step.capture]]
            id    = "new-reading"
            kind  = "reading"
            label = "Stand des neuen Zählers"
            per   = "register"
            fills = "new.readings"

            [[register]]
            code = "1.8.0"
            unit = "kWh"
        "#),
    ])
    .map_err(|errors| errors[0].to_string())?;

    let document = JobDocument::from_json(r#"{
        "type": "zaehlerwechsel", "reference": "SAP-000815", "due": "2027-01-31",
        "site": { "street": "Wiesengrund", "house_number": "2", "postcode": "4815", "town": "Musterstadt" },
        "customer": { "name": "O. Ostermann" }
    }"#)?;
    let today = Date::parse("2026-11-19")?;

    let faults = validate(&catalog, &document, today).expect_err("the postcode has four digits");
    assert_eq!(faults[0].field, "/site/postcode");
    assert_eq!(faults[0].code.as_str(), "invalid-postcode");
    assert_eq!(faults[0].sentence, "Die Postleitzahl hat fünf Ziffern.");
    Ok(())
}
```
