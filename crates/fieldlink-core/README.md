# fieldlink-core

The core of fieldlink: a catalogue of job types its author can test, two
decisions about a contracted job that always say why, and the rules a job, a
framework, a package, a visit and its result keep.

- `compile` turns the TOML files of a catalogue into a validated `Catalog` with a
  content version, or into every error with its file, line and column.
- `eligible` answers „Darf er?“: may this firm, and this person, do this job type
  on this day.
- `complete` answers „Ist es fertig?“: is the evidence of a visit complete.
- `golden::run` runs the golden tests a catalogue carries.
- `job::validate` checks a job document and returns the job or every fault with
  its field; `sheet` turns a spreadsheet row into such a document.
- `party::compile` reads a data directory: the Auftraggeber, the firms with their
  Nachweise, and the frameworks with lots and prices. `framework::assign` finds
  the firm whose framework covers a job.
- `package::summarise` sums up the jobs of a package without anything that identifies
  a customer.
- `appointment::check_agreement`, `check_announcement` and `check_statement` say
  whether a day fits the job type's policy (`none`, `agreed`, `notice`, `client`);
  `revision_step` whether a client's restated appointment applies, repeats or is stale.
- `visit::check_end` decides whether a visit may end with an outcome and who is
  responsible; `visit::after_failure` whether the job goes on.
- `photo::measure` gives the sharpness and brightness of a picture; `jpeg::frame`
  reads a baseline JPEG's size from its header and `jpeg::strip_metadata` removes what a
  camera adds; `scan::serial_of` finds the serial in a meter's label.
- `result::build` projects a pinned job type into its reviewed receiver contract. Repair and commissioning use bounded typed captures and per-visit success or failure receipts.
- `result::device_change` builds the result document of an exchanged device from
  the job and its visits.
- `accept::accept_by` gives the day by whose end silence accepts a submitted job,
  in working days of the Bundesland; `accept::check_objection` checks the defects
  and the note of an objection; `sample::picked` decides from a key and a job
  whether it is sampled.
- `owed::of_job` turns a job's acceptance and failed visits into owed items;
  `settle::settle` prices them by the framework in force into a firm's weekly
  statement in cents, with its canonical document and CSV; `settle::expect`
  tells the firm early what a job will bring.
- `record::build` answers „Darf er?“, „Ist es fertig?“ and „Was ist geschuldet?“
  for one job from its stored facts; `bundle::write` packs the record into a
  signed ZIP and `bundle::verify` checks one: archive, digests, signature and
  key, with a verdict in German.

Reasons are German sentences, because a coordinator and a Monteur read them.

[Documentation](https://hupe1980.github.io/fieldlink/docs/) ·
[Playground](https://hupe1980.github.io/fieldlink/playground/)

## Guarantees

- **Sans-I/O.** No clock, file, environment, network or random source. The day
  asked about is an argument; a signature is deterministic Ed25519 and needs no
  random source.
- **Deterministic.** Equal inputs give byte-identical answers, natively and in
  WebAssembly; no answer depends on a hash order.
- **Total.** Every parser and both decisions return a `Result` and never panic on
  input. Input that is not well-formed is refused with a code and a sentence; a
  refusal and a compile error are `std::error::Error`s, so `?` passes them on.
- **Float-free.** A reading is a decimal; money is whole cents.
- **Portable.** No `unsafe`; builds for `wasm32-unknown-unknown`.

## Example

`cargo add fieldlink-core`, then:

```rust
use fieldlink_core::{Date, Evidence, Id, JobFacts, Parties, SourceFile, compile, complete, eligible};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A catalogue is TOML: the Nachweis kinds, and one file per job type.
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
    let job = Id::parse("zaehlerwechsel")?;

    // „Darf er?“ The firm's entry ended on 31 December 2027.
    let parties = Parties::from_json(r#"{ "firm": { "name": "Elektro Meier GmbH", "nachweise": [
        { "kind": "installateurverzeichnis", "issuer": "Stadtwerke Musterstadt Netz",
          "valid_from": "2024-01-01", "valid_until": "2027-12-31",
          "review": { "by": "j.schmidt", "on": "2026-11-02" } }
    ] } }"#)?;
    let day = Date::parse("2028-01-12")?;

    let answer = eligible(&catalog, &job, &parties.firm, None, day)?;
    assert!(!answer.eligible);
    assert_eq!(
        answer.reasons[0].sentence,
        "Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2027 abgelaufen."
    );

    // „Ist es fertig?“ A visit that recorded nothing lacks every capture, in the order of the steps.
    let facts = JobFacts::from_json(r#"{ "registers": [{ "code": "1.8.0", "unit": "kWh" }] }"#)?;
    let answer = complete(&catalog, &job, &facts, &Evidence::default())?;
    assert!(!answer.complete);
    assert_eq!(answer.items[0].sentence, "Zähler wechseln: ‚Nummer des alten Zählers‘ fehlt.");
    Ok(())
}
```

## Licence

Licensed under either of the Apache License, Version 2.0 or the MIT license, at
your option.
