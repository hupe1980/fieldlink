+++
title = "Golden tests"
description = "Tests that live beside the catalogue: the inputs of a question and the answer its author expects."
weight = 50

[extra]
group = "Concepts"
head_title = "Golden tests: pin the answers of a catalogue"
+++

A golden test states the inputs of one question and the expected answer. It lives
in `tests/*.toml` of the catalogue, is compiled with it and run by
`fieldlink catalog check`. When a rule changes, the tests that now answer
differently say so before a job does.

## „Darf er?“

```toml
[test.expired-register-entry]
job  = "zaehlerwechsel"
ask  = "eligible"
on   = 2027-01-12
firm = [
  { kind = "handwerksrolle", issuer = "HWK Münster", valid_from = 2019-03-01, scopes = ["elektrotechniker"], review = { by = "j.schmidt", on = 2026-11-02 } },
  { kind = "installateurverzeichnis", issuer = "Stadtwerke Musterstadt Netz", valid_from = 2024-01-01, valid_until = 2026-12-31, review = { by = "j.schmidt", on = 2026-11-02 } },
]
expect = { eligible = false, because = ["firm/installateurverzeichnis: nachweis-expired"] }
```

`on` and `firm` are required. `person = [ … ]` asks about a person as well. The
records have the fields of the [parties file](@/docs/eligibility.md#the-records);
dates are TOML dates, without quotes. `expect` takes `eligible`, `because` and
`from`:

```toml
expect = { eligible = false, because = ["firm/installateurverzeichnis: nachweis-not-yet-valid"], from = 2027-02-01 }
```

## „Ist es fertig?“

```toml
[test.kept-photo]
job    = "zaehlerwechsel"
ask    = "complete"
facts  = { device = { serial = "1ESY1160123456" }, registers = [{ code = "1.8.1", unit = "kWh" }, { code = "1.8.2", unit = "kWh" }] }
expect = { complete = true, marks = ["old-meter/old-photo: photo-kept"] }

  [test.kept-photo.evidence]
  old-serial  = { scan = "1ESY1160123456" }
  old-reading = { reading = { "1.8.1" = "45210.5", "1.8.2" = "1200" } }
  old-photo   = { photo = { digest = "sha256:aa", findings = { sharp = false }, kept = "Zählerraum zu dunkel" } }
  # … the remaining captures
```

`facts` and `evidence` have the shapes of the
[records](@/docs/completeness.md#the-records); `evidence` is the table of
captures itself. `expect` takes `complete`, `because` and `marks`.

## What is compared

The verdict, `because`, `marks` and `from` must equal the answer exactly, lists in
the answer's order. An omitted list expects an empty one, and an omitted `from`
expects none. Each entry is the short form of a reason, an item or a mark:

| Form | Example |
|---|---|
| `<subject>/<nachweis>: <code>` | `person/elektrofachkraft: nachweis-missing` |
| `<step>/<capture>: <code>` | `old-meter/old-serial: mismatch` |
| `<step>/<capture>[<register>]: <code>` | `new-meter/new-reading[1.8.2]: missing`, `new-meter/new-reading[2.8.0]: unknown-register` |
| `<capture>: unknown-capture` | `extra: unknown-capture` |

Sentences are not compared, so rewording a label breaks no test.

## Expecting a refusal

Inputs that are not well-formed get no answer but a
[refusal](@/docs/completeness.md#refusals). A test of either question can expect
one by its code, and then states nothing else in `expect`:

```toml
[test.job-without-registers]
job    = "zaehlerwechsel"
ask    = "complete"
facts  = { device = { serial = "1ESY1160123456" } }
expect = { refused = "inconsistent-facts" }
```

The code is compared, the sentence is not.

## Running

Tests run in the order of their names, across all files, and every test whose
answer differs is reported. Change one expectation of each question:

```diff
--- catalog/example-msb/tests/eligibility.toml
-expect = { eligible = false, because = ["firm/installateurverzeichnis: nachweis-expired"] }
+expect = { eligible = false, because = ["firm/installateurverzeichnis: nachweis-missing"] }
```

```diff
--- catalog/example-msb/tests/completeness.toml
-expect = { complete = false, because = ["old-meter/old-photo: check-failed"] }
+expect = { complete = true }
```

The check names each test, what it expected and what the catalogue answers, and
exits with status 1:

```text
$ fieldlink catalog check catalog/example-msb  # exit 1
Test ‚expired-register-entry‘ weicht ab.
erwartet: nein
  firm/installateurverzeichnis: nachweis-missing
tatsächlich: nein
  firm/installateurverzeichnis: nachweis-expired
Test ‚unsharp-photo‘ weicht ab.
erwartet: fertig
tatsächlich: nicht fertig
  old-meter/old-photo: check-failed
```

A test that expects an answer and is refused fails with „tatsächlich: abgelehnt“
and the refusal; one that expects a refusal shows „erwartet: abgelehnt“ and the
code.

A test is checked when the catalogue compiles, like every other file: each
mistake is an error with its place. A name used in two files is `duplicate-id`, a
job type that does not exist `unknown-job`, and a key that the question needs or
that belongs to the other question, or a `refused` code that does not exist,
`invalid-test`.

## From Rust

`golden::run` returns how many tests passed, or every test that failed.

```rust
use fieldlink_core::{SourceFile, compile, golden};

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
        "#),
        file("tests/zaehlerwechsel.toml", r#"
            [test.new-reading-missing]
            job    = "zaehlerwechsel"
            ask    = "complete"
            facts  = { registers = [{ code = "1.8.0", unit = "kWh" }] }
            expect = { complete = false, because = ["exchange/new-reading: missing"] }

            [test.new-reading-missing.evidence]
            old-serial  = { scan = "1ESY1160123456" }
            old-reading = { reading = { "1.8.0" = "45210.5" } }
            new-serial  = { scan = "1ESY1160777001" }
        "#),
    ])
    .map_err(|errors| errors[0].to_string())?;

    assert_eq!(golden::run(&catalog).ok(), Some(1));
    Ok(())
}
```
