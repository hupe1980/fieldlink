+++
title = "The catalogue"
description = "The TOML format of a catalogue and its job types, the content version, every compile error and the limits."
weight = 20

[extra]
group = "Concepts"
head_title = "The catalogue: job types as TOML files"
+++

A catalogue is a directory of TOML files. Only `.toml` files are catalogue
content; anything else beside them is ignored.

```text
catalog.toml         the catalogue's name and its Nachweis kinds
jobs/<id>.toml       one job type per file; the file stem is its id
tests/<name>.toml    golden tests, any number of files
```

A `.toml` file anywhere else is an error (`unexpected-file`). Unknown keys are
errors, so a typo never silently changes a rule.

## Author a field job

Start with the [site inspection](https://github.com/hupe1980/fieldlink/blob/main/catalog/example-field-work/jobs/site-inspection.toml).
Its `postal-work.v1` policy accepts a real address without a customer or asset.
Its `work-report.v1` contract passes the selected observations to the receiver.

1. Give the file a new job type ID and set its German name and step labels.
2. Add text or choice captures. Mark the fields for the receiver with
   `fills = "data.observations"`. A choice sends the stable option ID.
   A work-report capture without a binding participates in completeness and
   its value is discarded after a successful submission.
3. Add the job ID and its price to the authorised firm's
   [framework](@/docs/frameworks.md). A site-reference policy also needs a site grant.
4. Add a golden case under `tests/` and run `fieldlink catalog check <DIR>`.
   On startup the service pins the published version for new orders. Open visits
   continue with the catalogue under which their jobs arrived.

For a receiver with a prescribed format, select one of the specialised
[result contracts](@/docs/result-document.md). The phone and the server use the
same catalogue for completeness in either case.

## catalog.toml

```toml
[catalogue]
name = "Beispielkatalog Messstellenbetrieb"

[nachweis.handwerksrolle]
subject = "firm"                       # firm | person
label   = "Eintrag in der Handwerksrolle"
scopes  = ["elektrotechniker", "installateur-heizungsbauer"]   # optional
rule    = "DE-HwO-1-1"                 # optional

[check.sharp]                          # optional
threshold = 100                        # 1–100000, default 100
```

A **Nachweis** is a dated proof that a firm or a person holds a qualification.
German law and the network operators' rules let only qualified firms and people
work on a metering installation: the firm is entered in the Handwerksrolle (the
register of craft businesses) and in a Netzbetreiber's Installateurverzeichnis
(its list of admitted installers), the Monteur is an Elektrofachkraft (a
qualified electrician). A Nachweis kind declares one such proof; the records of
who holds it are [kept elsewhere](@/docs/eligibility.md#the-records).

`subject` says who holds the proof, a `firm` or a `person`. `scopes` are what one
record of the kind may cover, such as the trade an entry in the Handwerksrolle is
for.

`rule` names the paragraph that requires the proof. A **rule id** is a
jurisdiction, `DE` or `EU`, then the instrument and the place in it, joined by
hyphens: `DE-NAV-13-2` is § 13 Abs. 2 of the Niederspannungsanschlussverordnung
(NAV). Every rule id resolves to a row of the [Sources](@/docs/sources.md) with
the primary text.

`[check.sharp] threshold` is the least measure of sharpness a photo needs to pass
the check `sharp`. The service [measures each photo](@/docs/photo-checks.md) and
stores the measure with it. The value 100 is provisional: it separates the sample
photos, and no set of real meter photos has been measured yet. The threshold is
part of the version.

## jobs/&lt;id&gt;.toml

```toml
name      = "Zählerwechsel Strom"
result    = "device-change.v1"
attempts  = 2                          # optional, 1–9, default 1
prices    = ["done", "wasted-trip"]    # at least one
retention = "messgeraet-5"             # messgeraet-5 | werk-2 | bauwerk-5

[price_for]
accepted     = "done"                  # the item an accepted job earns
failed-visit = "wasted-trip"           # optional: the item a paid failed visit earns

[[requires.firm]]                       # or [[requires.person]]
nachweis = "handwerksrolle"
scope    = "elektrotechniker"          # optional; one of the kind's scopes

[[step]]
id    = "old-meter"
label = "Alten Zähler ablesen"

  [[step.capture]]
  id     = "old-serial"
  kind   = "scan"
  label  = "Zählernummer scannen"
  expect = "device.serial"
  fills  = "old.serial"

[appointment]
policy    = "notice"                   # none | agreed | notice | client
lead_days = 14                         # notice only, 14–90, default 14

[[register]]                            # optional, any number up to 16
code = "1.8.0"
unit = "kWh"                           # kWh | m3
```

`requires.firm` and `requires.person` are what [„Darf er?“](@/docs/eligibility.md)
checks. The steps and their captures, in file order, are what
[„Ist es fertig?“](@/docs/completeness.md) walks. An optional `id` key must equal the file stem.

The job type selects an intake policy and a receiver contract. Both belong to its catalogue version.

| Key | Meaning |
|---|---|
| `profile` | Intake and site policy. `meter-address.v1` accepts meter inputs and requires a named customer. `address-work.v1` requires a postal address and assets. `authorised-site.v1` requires assets and a scoped site reference. `postal-work.v1` accepts postal work without assets. `device-work.v1` is work on a meter at a postal address, known by its serial and not by a customer: the profile of [requested work](@/docs/work-requests.md). Every profile but the first accepts jobs without a householder. |
| `result` | The [receiver contract](@/docs/result-document.md) for completed and terminally failed visits. Select `work-report.v1` for catalogue-defined observations, or a typed exchange, repair or commissioning contract. |
| `attempts` | The failed visit that ends a job: with `2`, a job is over after the second visit at which the Monteur could not work. 1 to 9; without the key it is 1. |
| `prices` | The price items: what can be owed for one job of this type. The sample has `done`, a finished job, and `wasted-trip`, a Fehlfahrt: the Monteur came and could not work. A [framework](@/docs/frameworks.md#frameworks-id-toml) states the amount of each. |
| `[price_for]` | Which price item an accepted job earns (`accepted`, required) and which a paid failed visit earns (`failed-visit`, optional, another item). Each names an item of `prices`. Which failed visits are paid, the [framework](@/docs/frameworks.md#frameworks-id-toml) says; see [statements](@/docs/statements.md#what-is-owed). |
| `[appointment]` | Required. How the appointment is reached, as on [appointments](@/docs/appointments.md): `policy = "none"`, deadline-only work; `"agreed"`, with `window = true` when only a clock window will do; `"notice"`, a written announcement `lead_days` ahead (14–90, default 14); `"client"`, booked by the Auftraggeber, with `window = true` when only a clock window will do. An optional `rule` names the rule id it follows. A key of another policy is an error. |
| `retention` | How long the job's record is kept. `messgeraet-5`, work on a measuring device: five years. [§ 31 Abs. 2 Nr. 4 MessEG](https://www.gesetze-im-internet.de/messeg/__31.html) has the Verwender keep evidence of work on a device until three months after its Eichfrist ends, at most five years; the Eichfrist is the Verwender's to know, so fieldlink keeps the maximum for it as its processor. `werk-2`, a work: two years, and `bauwerk-5`, a building work: five years, the limitation periods of [§ 634a Abs. 1 BGB](https://www.gesetze-im-internet.de/bgb/__634a.html). An [erasure](@/docs/api.md#erasure) is not held by it. |

`[[register]]` states the registers of a job that names none: a
[job document](@/docs/job-document.md#registers) without `registers` gets them,
and a document's own registers win. A code is 1 to
20 digits and `. : * -`, each code once. A job type that reads each register and
states none refuses such a document with `registers-required`. The registers are
part of the version.

A job type has at least one step and a step at least one capture. Step ids are
unique in the job type, and so are capture ids. Each capture has `id`, `kind`,
`label`, an optional `fills` and the one key of its kind:

| `kind` | Its key | Values |
|---|---|---|
| `scan` | `expect`, optional | `"device.serial"`: the scan must name the job's serial |
| `reading` | `per`, required | `"register"`: one reading for each register of the job |
| `photo` | `checks`, optional | `["sharp"]`: checks the capturing app must have passed |
| `text` | | A nonblank test reference of at most 80 UTF-8 bytes. |
| `opaque` | | The bounded signed commissioning record. |
| `signature` | `unless`, optional | a visit fact that waives it, such as `"nobody-present"` |
| `choice` | `options`, required | 2 to 20 of `{ id = "intact", label = "unversehrt" }` |

A scan is compared by the meter's identification number. A meter's label holds a
frame, `{V1`, one field per line, `}`, and the field `AA` is that number; a scan
that is such a frame is compared by its `AA` field, any other scan by its text
without surrounding blanks.

`fills` names the field of the result that the capture fills. A capture without
it is evidence of the visit and no part of the result. Each field takes one kind
of capture and is filled at most once; a job type fills each required field.

| `fills` | `kind` | |
|---|---|---|
| `old.serial` | `scan` | required |
| `old.readings` | `reading` | required |
| `old.photo` | `photo` | optional |
| `new.serial` | `scan` | required |
| `new.readings` | `reading` | required |
| `new.photo` | `photo` | optional |
| `new.number` | `text` | optional: the device's own number, such as its identification number |
| `new.approval` | `text` | optional: the type approval on the plate |
| `new.marking_year` | `text` | optional: the year of the metrology marking |
| `seals` | `choice` | optional for exchange |
| `data.observations` | `text` or `choice` | A work report lists the selected captures in declared order. |
| `data.outcome_code` | `choice` | required for repair |
| `data.test_reference` | `text` | required for repair |
| `data.record_b64` | `opaque` | required for commissioning. The service derives the digest from the same bytes. |

The sample has two steps, the old meter and the new one. The local schema registry ships with the service. New receiver formats require a reviewed schema, typed projection, failure case and fixtures. Catalogue authors can reuse those contracts under different job types and site policies. The complete metering sample is
[`catalog/example-msb`](https://github.com/hupe1980/fieldlink/tree/main/catalog/example-msb).

## Version

A compiled catalogue has a version, `sha256:` and 64 hex digits, over its name,
Nachweis kinds, sharpness threshold and job types. Comments, formatting, file order and golden tests do
not change it; one changed character of a rule does. Every answer names the
version it was decided under.

## Compile errors

`compile` returns the catalogue or every error it found, sorted by file and
position. The command line prints one per line as `file:line:column: sentence [code]`.
Three mistakes in one file, a value of the wrong type, a Nachweis that is not
declared and a misspelled key:

```diff
--- catalog/example-msb/jobs/zaehlerwechsel.toml
-prices    = ["done", "wasted-trip"]
+prices    = "done"
-nachweis = "installateurverzeichnis"
+nachweis = "installateurverzeichniss"
-  label  = "Foto des alten Zählers"
+  lable  = "Foto des alten Zählers"
```

```text
$ fieldlink catalog check catalog/example-msb  # exit 1
jobs/zaehlerwechsel.toml:4:13: Der Wert von ‚prices‘ muss eine Liste sein. [wrong-type]
jobs/zaehlerwechsel.toml:16:12: Der Nachweis ‚installateurverzeichniss‘ ist im Katalog nicht erklärt. [unknown-nachweis]
jobs/zaehlerwechsel.toml:40:3: Der Schlüssel ‚label‘ fehlt. [missing-key]
jobs/zaehlerwechsel.toml:43:3: Der Schlüssel ‚lable‘ ist nicht vorgesehen. [unknown-key]
```

The misspelled key is two errors: `label` is missing and `lable` is unknown. Only
a file that is not valid TOML at all reports that one error and is not read
further. Golden tests are checked against the job types only once the catalogue
itself has no error.

| Code | Sentence |
|---|---|
| `toml-syntax` | Die Datei ist kein gültiges TOML. |
| `unknown-key` | Der Schlüssel ‚…‘ ist nicht vorgesehen. |
| `missing-key` | Der Schlüssel ‚…‘ fehlt. |
| `wrong-type` | Der Wert von ‚…‘ muss ein Text sein. |
| | Der Wert von ‚…‘ muss eine Liste sein. |
| | Der Wert von ‚…‘ muss eine Tabelle sein. |
| | Der Wert von ‚…‘ muss ein Datum (JJJJ-MM-TT) sein. |
| | Der Wert von ‚…‘ muss true oder false sein. |
| | Der Wert von ‚…‘ muss eine ganze Zahl sein. |
| `invalid-id` | ‚…‘ ist kein Bezeichner: Kleinbuchstaben, Ziffern und Bindestriche, beginnend mit einem Buchstaben, höchstens 64 Zeichen. |
| `duplicate-id` | ‚…‘ kommt mehrfach vor. |
| `unknown-nachweis` | Der Nachweis ‚…‘ ist im Katalog nicht erklärt. |
| `wrong-subject` | ‚…‘ passt nicht: Ein Nachweis gilt entweder für die Firma (firm) oder für die Person (person). |
| | ‚…‘ ist ein Nachweis für Personen und kann nicht von der Firma verlangt werden. |
| | ‚…‘ ist ein Nachweis für Firmen und kann nicht von der Person verlangt werden. |
| `unknown-scope` | Der Nachweis kennt den Umfang ‚…‘ nicht. |
| `unknown-capture-kind` | Die Erfassungsart ‚…‘ gibt es nicht. |
| `unknown-check` | Die Prüfung ‚…‘ gibt es nicht. |
| `unknown-fact` | Die Angabe ‚…‘ gibt es nicht. |
| `unknown-per` | Einen Zählerstand je ‚…‘ gibt es nicht. |
| `unknown-retention` | Die Aufbewahrungsklasse ‚…‘ gibt es nicht. |
| `invalid-rule-id` | ‚…‘ ist keine Regelkennung wie DE-NAV-13-2. |
| `empty` | ‚…‘ hat zu wenige Einträge. |
| `unexpected-file` | Die Datei gehört nicht an diese Stelle eines Katalogs. |
| `job-id-mismatch` | Die Kennung ‚…‘ passt nicht zum Dateinamen. |
| `unknown-job` | Den Auftragstyp ‚…‘ gibt es nicht. |
| `invalid-test` | Der Test passt nicht zu seiner Frage: ‚…‘ fehlt, ist hier nicht vorgesehen oder hat einen unzulässigen Wert. |
| `invalid-register` | ‚…‘ passt nicht zu einem Zählwerk: eine Kennzahl aus 1 bis 20 Ziffern und den Zeichen . : * und -, mit der Einheit kWh oder m3. |
| `unknown-result` | Die Ergebnisform ‚…‘ gibt es nicht. Bekannt ist: device-change.v1, repair.v1, commissioning.v1, work-report.v1. |
| `unknown-result-field` | Das Ergebnisfeld ‚…‘ gibt es nicht. Bekannt sind: old.serial, old.readings, old.photo, new.serial, new.readings, new.photo, new.number, new.approval, new.marking_year, seals, data.outcome_code, data.test_reference, data.record_b64, data.observations. |
| `result-field-kind` | Das Ergebnisfeld ‚…‘ passt nicht zur Art der Erfassung. |
| | Das Ergebnisfeld ‚…‘ füllt nur eine Erfassung der Art Zählerstand (reading). |
| | Das Ergebnisfeld ‚…‘ füllt nur eine Erfassung der Art Foto (photo). |
| | Das Ergebnisfeld ‚…‘ füllt nur eine Erfassung der Art Auswahl (choice). |
| `result-field-twice` | Das Ergebnisfeld ‚…‘ wird von mehr als einer Erfassung gefüllt. |
| `result-field-missing` | Keine Erfassung füllt das Ergebnisfeld ‚…‘. |
| `invalid-value` | Der Wert von ‚attempts‘ liegt nicht zwischen 1 und 9. |
| | Der Wert von ‚threshold‘ liegt nicht zwischen 1 und 100.000. |

`wrong-subject` covers a `subject` that is neither `firm` nor `person` and a
person's kind required of the firm or the reverse. `empty` names `prices`, `step`,
`capture` or `options`; `duplicate-id` also names a register stated twice. A date is a TOML date without a time; only golden tests
have dates and flags. `invalid-value` is a whole number outside its range.
`unknown-job` and `invalid-test` concern
[golden tests](@/docs/golden-tests.md).

## Limits

Input beyond a limit is refused with the limit's code, as a compile error for a
catalogue and as a refusal for records.

| Code | Limit | Sentence |
|---|---|---|
| `limit-file-size` | 256 KiB per file | Die Datei ist größer als 256 KiB. |
| `limit-files` | 200 files per catalogue | Ein Katalog hat höchstens 200 Dateien. |
| `limit-steps` | 50 steps per job type | Ein Auftragstyp hat höchstens 50 Schritte. |
| `limit-captures` | 20 captures per step | Ein Schritt hat höchstens 20 Erfassungen. |
| `limit-options` | 20 options per choice | Eine Auswahl hat höchstens 20 Möglichkeiten. |
| `limit-label` | 200 characters per name, label or `result` | Ein Text im Katalog hat höchstens 200 Zeichen. |
| `limit-records` | 1,000 Nachweise per firm or person | Eine Firma oder Person hat höchstens 1.000 Nachweise. |
| `limit-registers` | 16 registers per job or job type | Ein Auftrag hat höchstens 16 Zählwerke. |
| `limit-evidence` | 1,000 captures per visit | Ein Besuch hat höchstens 1.000 Erfassungen. |
| `limit-text` | 500 characters per string in a record; a scan may be 4 KiB, since it can hold a statement a device signed | Ein Text hat höchstens 500 Zeichen. |

An id is 1 to 64 lower-case letters, digits and hyphens, starting with a letter.

## From Rust

`compile` takes the files as text; it reads no directory itself.

```rust
use fieldlink_core::{SourceFile, compile};

let catalog = compile(&[SourceFile {
    path: "catalog.toml".to_owned(),
    text: "[catalogue]\nname = \"Beispiel\"\nnmae = \"x\"\n".to_owned(),
}]);

let errors = catalog.expect_err("an unknown key is an error");
assert_eq!((errors[0].line, errors[0].column), (3, 1));
assert_eq!(errors[0].code.as_str(), "unknown-key");
assert_eq!(errors[0].sentence, "Der Schlüssel ‚nmae‘ ist nicht vorgesehen.");
// An error prints as its place and its sentence, and is a `std::error::Error`.
assert_eq!(errors[0].to_string(), "catalog.toml:3:1: Der Schlüssel ‚nmae‘ ist nicht vorgesehen.");
```
