+++
title = "„Ist es fertig?“"
description = "Whether a visit's evidence is complete: what each kind of capture needs, the order of the unmet items, marks and the refusals."
weight = 40

[extra]
group = "Concepts"
head_title = "„Ist es fertig?“: completeness of a visit's evidence"
+++

`complete` takes a catalogue, a job type, the job's facts and the evidence of a
visit. It answers yes, or no with every unmet item in the order a Monteur meets
them, so nothing is found missing after he has left.

A job type lists the **captures** of a visit, step by step: what the Monteur
scans, reads, photographs and chooses
([the catalogue](@/docs/catalogue.md#jobs-id-toml)). The evidence is what a visit
recorded for them.

## The records

The **facts** are what the job brings with it:

```json
{ "device": { "serial": "1ESY1160123456" },
  "registers": [{ "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.2", "unit": "kWh" }],
  "facts": ["nobody-present"] }
```

All three keys are optional. A register states its `code`, 1 to 20 characters of
digits and `. : * -` and named once, and its `unit`, `kWh` or `m3`. `facts` are
visit facts a signature's `unless` can name; the sample job type has no signature
and its `facts.json` names none.

The **evidence** is what the visit recorded, by capture id:

```json
{ "captures": {
    "old-serial":  { "scan": "1ESY1160123456" },
    "old-reading": { "reading": { "1.8.1": "45210.5", "1.8.2": "1200" } },
    "old-photo":   { "photo": { "digest": "sha256:aa", "findings": { "sharp": false },
                                "kept": "Zählerraum zu dunkel" } },
    "marks":       { "choice": "intact" }
} }
```

Unknown fields are refused. fieldlink never opens a photo or a signature: a
digest names the file, and `findings` are what the capturing app reported.

## The rule

Steps and captures are walked in the order of the job type.

| Capture | Unmet when |
|---|---|
| any | no evidence, or evidence of another kind → `missing` |
| `scan` | empty → `missing`; `expect` set and the scanned serial differs from the job's serial → `mismatch`, with `expected` and `actual`. The scanned serial is the identification number of a [meter label](@/docs/catalogue.md#jobs-id-toml), else the text; whitespace around it does not count |
| `reading` | for each register of the job, in the job's order: no value → `missing`; not a reading → `not-a-number`. Then each value for a register the job does not name → `unknown-register`. All three name the `register` |
| `photo` | a required check has no finding or the finding `false` → `check-failed`, with the `check`, unless the photo was kept |
| `choice` | the value is not the id of an option → `not-an-option` |
| `signature` | only when absent; never when the fact its `unless` names is among the job's facts |

Last, every evidence entry whose id the job type does not define is
`unknown-capture`, in id order and without a step.

A **reading** is digits with at most one dot between them: at most 12 before and
3 after. `45.21o`, `1,5`, `+5` and `1e3` are not readings. A reading is never a
float.

A **kept photo** is complete but marked. A Monteur in a dark meter room cannot
take a sharp photo, and sending him back does not make the room brighter. If
`kept` gives a reason, the failed check becomes a mark `photo-kept` instead of an
unmet item: the visit is complete, and the reason stays with the answer for
whoever accepts the work. A blank reason keeps nothing.

A check that never ran has not passed: a required check without a finding fails.

## The items and marks

Every sentence begins with the label of its step, because two steps may have a
capture of the same label: the sample asks for a „Zählerstand“ twice.

| Code | Sentence |
|---|---|
| `missing` | Alten Zähler ablesen: ‚Foto des alten Zählers‘ fehlt. |
| | Neuen Zähler einbauen: ‚Zählerstand‘ fehlt für Zählwerk 1.8.2. |
| `mismatch` | Alten Zähler ablesen: Die gescannte Zählernummer passt nicht zum Auftrag. |
| `not-a-number` | Alten Zähler ablesen: ‚Zählerstand‘ für Zählwerk 1.8.2 ist keine Zahl. |
| `unknown-register` | Neuen Zähler einbauen: ‚Zählerstand‘ für Zählwerk 2.8.0 gehört nicht zu diesem Auftrag. |
| `check-failed` | Neuen Zähler einbauen: ‚Foto des neuen Zählers‘ ist unscharf. |
| `not-an-option` | Neuen Zähler einbauen: Die Auswahl bei ‚Eichmarken und Plomben‘ ist nicht vorgesehen. |
| `unknown-capture` | ‚extra‘ gehört nicht zu diesem Auftragstyp. |
| `photo-kept` (mark) | Alten Zähler ablesen: ‚Foto des alten Zählers‘ wurde trotz Prüfhinweis verwendet (Zählerraum zu dunkel). |

`unknown-capture` has no step. A mark is given whether or not the visit is
complete.

## The answer

The sample's `evidence-open.json`, asked with [`--json`](@/docs/cli.md#complete)
and broken into lines:

```json
{
  "catalog": "sha256:a6321b4347e21e3647a2c9384fd6cd9598794a58f2c82a33110ee0193c487f91",
  "job": "zaehlerwechsel",
  "complete": false,
  "items": [
    {"code": "mismatch", "step": "old-meter", "capture": "old-serial", "register": null, "check": null, "expected": "1ESY1160123456", "actual": "1ESY1160999999", "sentence": "Alten Zähler ablesen: Die gescannte Zählernummer passt nicht zum Auftrag."},
    {"code": "missing", "step": "old-meter", "capture": "old-reading", "register": "1.8.2", "check": null, "expected": null, "actual": null, "sentence": "Alten Zähler ablesen: ‚Zählerstand‘ fehlt für Zählwerk 1.8.2."},
    {"code": "check-failed", "step": "new-meter", "capture": "new-photo", "register": null, "check": "sharp", "expected": null, "actual": null, "sentence": "Neuen Zähler einbauen: ‚Foto des neuen Zählers‘ ist unscharf."}
  ],
  "marks": []
}
```

The field order is fixed and absent values are `null`. `catalog` is the version
the visit was decided under. A mark has `code`, `step`, `capture`, `reason` and
`sentence`.

## Refusals

| Code | Sentence |
|---|---|
| `unknown-job` | Den Auftragstyp ‚…‘ gibt es nicht. |
| `inconsistent-facts` | Der Auftrag nennt kein Zählwerk, der Auftragstyp verlangt aber einen Zählerstand je Zählwerk. |
| | Der Auftrag nennt keine Zählernummer, der Auftragstyp vergleicht aber die gescannte mit ihr. |
| `invalid-input` | Die Angaben zum Auftrag sind nicht lesbar. |
| | Die Erfassungen des Besuchs sind nicht lesbar. |
| | Die Zählwerke des Auftrags sind ungültig oder doppelt genannt. |
| `limit-registers`, `limit-evidence`, `limit-text`, `limit-file-size` | see [Limits](@/docs/catalogue.md#limits) |

## From Rust

A refusal and a compile error are `std::error::Error`s that print their sentence,
so `?` passes them on.

```rust
use fieldlink_core::{Evidence, Id, JobFacts, SourceFile, compile, complete};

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

            [[step.capture]]
            id     = "old-photo"
            kind   = "photo"
            label  = "Foto des alten Zählers"
            checks = ["sharp"]
            fills  = "old.photo"
        "#),
    ])
    .map_err(|errors| errors[0].to_string())?;

    let facts = JobFacts::from_json(r#"{ "registers": [{ "code": "1.8.0", "unit": "kWh" }] }"#)?;
    let evidence = Evidence::from_json(r#"{ "captures": {
        "old-serial":  { "scan": "1ESY1160123456" },
        "old-reading": { "reading": { "1.8.0": "45210.5" } },
        "new-serial":  { "scan": "1ESY1160777001" },
        "new-reading": { "reading": { "1.8.0": "0" } },
        "old-photo":   { "photo": { "digest": "sha256:aa", "findings": { "sharp": false },
                                    "kept": "Zählerraum zu dunkel" } }
    } }"#)?;

    let job = Id::parse("zaehlerwechsel")?;
    let answer = complete(&catalog, &job, &facts, &evidence)?;

    assert!(answer.complete);
    assert_eq!(answer.marks[0].code.as_str(), "photo-kept");
    assert_eq!(answer.marks[0].reason, "Zählerraum zu dunkel");
    Ok(())
}
```
