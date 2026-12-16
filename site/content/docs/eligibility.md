+++
title = "„Darf er?“"
description = "Whether a firm, and optionally a person, may do a job type on a day: the rule, the reasons and their order, and the refusals."
weight = 30

[extra]
group = "Concepts"
head_title = "„Darf er?“: eligibility of a firm and a person"
+++

`eligible` takes a catalogue, a job type, a firm's Nachweise, optionally a
person's, and a day. It answers yes, or no with one reason for every requirement
of the job type that is not met. The day is always an argument; nothing reads a
clock.

A **Nachweis** is a dated proof that a firm or a person holds a qualification,
such as a firm's entry in a Netzbetreiber's Installateurverzeichnis. The
[catalogue](@/docs/catalogue.md#catalog-toml) declares the kinds and which of
them a job type requires. The service asks the same question
[before a package is called off](@/docs/packages.md#the-call-off), with the firm's
records from the [data directory](@/docs/frameworks.md#firms-id-toml).

## The records

```json
{
  "firm": {
    "name": "Elektro Meier GmbH",
    "nachweise": [
      { "kind": "installateurverzeichnis", "issuer": "Stadtwerke Musterstadt Netz",
        "number": "IV-2024-117",
        "valid_from": "2024-01-01", "valid_until": "2027-12-31",
        "scopes": [],
        "review": { "by": "j.schmidt", "on": "2026-11-02" } }
    ]
  },
  "person": { "name": "Kemal Aydın", "nachweise": [] }
}
```

`kind`, `issuer` and `valid_from` are required. Without `valid_until` a record
has no end. `review` says who looked at the document and when. `person` is
optional. Unknown fields are refused.

## The rule

A record meets a requirement on a day when all of this holds:

- it is of the required kind and carries the required scope, if one is required;
- the day is not before `valid_from` and not after `valid_until`;
- it has a `review`.

**An unreviewed record never counts.** A record is a claim until a person has
seen the document behind it. If uploading one were enough, a firm could make
itself eligible; so adding an unreviewed record never turns a no into a yes.

## The reasons

| Code | Sentence | Carries |
|---|---|---|
| `nachweis-missing` | Der Nachweis ‚…‘ fehlt. | |
| `nachweis-not-yet-valid` | Der Nachweis ‚…‘ gilt erst ab 01.02.2027. | `from` |
| `nachweis-not-reviewed` | Der Nachweis ‚…‘ ist noch nicht geprüft. | |
| `nachweis-expired` | Der Nachweis ‚…‘ ist am 31.12.2027 abgelaufen. | `until` |
| `nachweis-out-of-scope` | Der Nachweis ‚…‘ deckt ‚…‘ nicht ab. | |

Every reason also has `subject` (`firm` or `person`), `nachweis` (the kind) and
`scope` (what the job type requires). No reason carries a record's number or
issuer.

**Order.** The firm's requirements come first, then the person's, each in the
order of the job type. The person's requirements are checked only when a person
is asked about.

**Which reason.** A record that fails is named by its gravest fault: a missing
scope, else an end that has passed, else a missing review, else a start that lies
ahead. When a holder has several records of a kind, the one that is cured soonest
decides: by waiting, then by a reviewer, then by a renewal, then by another
document. Among records not yet valid the earliest start decides, among expired
ones the latest end.

**From when.** `nachweis-not-yet-valid` is therefore given only for a record that
is reviewed and in scope, and its `from` is a promise: on that day the reason is
gone. The answer's own `from` is the latest `from` of its reasons, and is present
only if every reason has one. „Frühestens ab …“ is never said while something
other than time is in the way.

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2023-06-01  # exit 1
Nein:
Der Nachweis ‚Eintrag im Installateurverzeichnis‘ gilt erst ab 01.01.2024.
Frühestens ab 01.01.2024.
```

## The answer

The answer has `catalog` (the catalogue version), `job`, `on`, `eligible`,
`reasons` and `from`, in this order; a reason has `code`, `subject`, `nachweis`,
`scope`, `until`, `from` and `sentence`. Absent values are `null`, so equal inputs
give equal bytes. [`--json`](@/docs/cli.md#eligible) prints it.

## Refusals

Input that is not well-formed gets no answer, only a code and a sentence.
A record that does not fit the catalogue is refused, never skipped.

| Code | Sentence |
|---|---|
| `unknown-job` | Den Auftragstyp ‚…‘ gibt es nicht. |
| `unknown-nachweis` | Der Nachweis ‚…‘ ist im Katalog nicht erklärt. |
| `wrong-subject` | Der Nachweis ‚…‘ gehört zu einer Person, nicht zu einer Firma. |
| | Der Nachweis ‚…‘ gehört zu einer Firma, nicht zu einer Person. |
| `invalid-input` | Die Nachweise von Firma und Person sind nicht lesbar. |
| | Die Angaben nennen keine Person. |
| | Der Nachweis ‚…‘ endet vor seinem Beginn. |
| | Das Datum ist kein Kalendertag in der Form JJJJ-MM-TT. |
| `limit-records`, `limit-text`, `limit-file-size` | see [Limits](@/docs/catalogue.md#limits) |

## From Rust

```rust
use fieldlink_core::{Date, Id, Parties, SourceFile, compile, eligible};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = |path: &str, text: &str| SourceFile { path: path.into(), text: text.into() };
    let catalog = compile(&[
        file("catalog.toml", r#"
            [catalogue]
            name = "Beispiel"

            [nachweis.installateurverzeichnis]
            subject = "firm"
            label   = "Eintrag im Installateurverzeichnis"
        "#),
        file("jobs/zaehlerwechsel.toml", r#"
            name      = "Zählerwechsel Strom"
            result    = "device-change.v1"
            prices    = ["done"]
            retention = "messgeraet-5"
            appointment = { policy = "agreed" }
            price_for = { accepted = "done" }

            [[requires.firm]]
            nachweis = "installateurverzeichnis"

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
        "#),
    ])
    .map_err(|errors| errors[0].to_string())?;

    let parties = Parties::from_json(r#"{ "firm": { "name": "Elektro Meier GmbH", "nachweise": [
        { "kind": "installateurverzeichnis", "issuer": "Stadtwerke Musterstadt Netz",
          "valid_from": "2027-02-01", "review": { "by": "j.schmidt", "on": "2026-11-02" } }
    ] } }"#)?;

    let job = Id::parse("zaehlerwechsel")?;
    let day = Date::parse("2027-01-12")?;
    let answer = eligible(&catalog, &job, &parties.firm, None, day)?;

    assert!(!answer.eligible);
    assert_eq!(answer.reasons[0].code.as_str(), "nachweis-not-yet-valid");
    assert_eq!(answer.reasons[0].sentence, "Der Nachweis ‚Eintrag im Installateurverzeichnis‘ gilt erst ab 01.02.2027.");
    assert_eq!(answer.from, Date::parse("2027-02-01").ok());
    Ok(())
}
```
