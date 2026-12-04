+++
title = "The CLI"
description = "Use the fieldlink CLI for catalogues, field decisions, imports, receiver rehearsals and record verification. Includes JSON output and exit statuses."
weight = 60

[extra]
group = "Reference"
head_title = "The fieldlink CLI: commands, JSON output and exit statuses"
+++

```text
fieldlink catalog check <DIR>
fieldlink catalog show  <DIR> <JOB>
fieldlink eligible <DIR> --job <JOB> --parties <FILE> --on <YYYY-MM-DD> [--person] [--json]
fieldlink complete <DIR> --job <JOB> --facts <FILE> --evidence <FILE> [--json]
fieldlink job import <FILE> --server <URL> [--token-env <VAR>] [--dry-run]
fieldlink job why <REFERENCE> --server <URL> [--token-env <VAR>]
fieldlink job result <REFERENCE> [--visit <VISIT_ID>] --server <URL> [--token-env <VAR>]
fieldlink posting check <TRIAL_DIR> [--catalog <DIR>] [--expect] [--json]
fieldlink play --until <STATE> --server <URL> [--json]
fieldlink record verify <FILE> [--keys <KEYS>] [--require-published] [--json]
fieldlink record export [<REFERENCE> | --last] --server <URL> --out <FILE> [--token-env <VAR>]
fieldlink record keygen --out <FILE>
```

`<DIR>` is a [catalogue directory](@/docs/catalogue.md). The catalogue and decision
commands, `posting check` and the record verifier work offline. The `job` commands,
`play` and `record export` use a [running service](@/docs/running.md). Install the binary
with `cargo install fieldlink`, or `cargo install --path crates/fieldlink` from a checkout. Run `fieldlink <command> --help`
for the available options.

## Exit status

| Status | `eligible`, `complete` | `catalog check`, `catalog show` |
|---|---|---|
| 0 | yes: „Ja.“, „Fertig.“ | the check passed, the job type was shown |
| 1 | no: „Nein:“, „Noch nicht fertig:“ | the catalogue has errors, or a golden test differs |
| 2 | no answer: wrong usage, an input that cannot be read or is refused, a catalogue with errors | wrong usage, a directory that cannot be read, a job type that does not exist |

| Status | `job import` | `job why` | `job result` |
|---|---|---|---|
| 0 | every row is ready, or was imported | a firm has the job and may do it on its due day | the result is printed |
| 1 | a row needs attention, or the service refused the list | no firm has it, or the firm may not | the job has no result yet, or the service refused |
| 2 | wrong usage, a file that cannot be read, a service that cannot be reached | wrong usage, a job that does not exist, a service that cannot be reached | wrong usage, a job that does not exist, a service that cannot be reached |

| Status | `play` | `record verify` | `record export`, `record keygen` |
|---|---|---|---|
| 0 | the state is reached | the bundle is valid (with `--require-published`: and signed by a published key) | the file was written |
| 1 | the service refused a step | the bundle is invalid, too large or unreadable, or its key is not among the keys given | the job has no record, the service refused, or the file exists |
| 2 | the service is not in development mode, or wrong usage | wrong usage | wrong usage |

The status of a question is its verdict, so a script needs nothing else:

```sh
fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2027-01-12 --person && echo dispatch
```

## catalog check

Compiles the catalogue and runs its [golden tests](@/docs/golden-tests.md). The
line names the catalogue, the first twelve hex digits of its version, and what
passed.

```text
$ fieldlink catalog check catalog/example-msb
Katalog ‚Beispielkatalog Messstellenbetrieb‘ 9b70e7943c9c: 1 Auftragstyp, 23 Tests bestanden.
```

With errors it prints each as `file:line:column: sentence [code]`
([every code](@/docs/catalogue.md#compile-errors)); for every failing test it
prints the test, „erwartet“ and „tatsächlich“.

## catalog show

Prints a job type as a person reads it: what the firm and the Monteur need, then
the numbered steps with their captures, all from the catalogue's labels. A
required scope follows its Nachweis after „·“.

```text
$ fieldlink catalog show catalog/example-msb zaehlerwechsel
Zählerwechsel Strom
Die Firma braucht:
  - Eintrag in der Handwerksrolle · elektrotechniker
  - Eintrag im Installateurverzeichnis
Der Monteur braucht:
  - Elektrofachkraft (Erklärung des Arbeitgebers) · niederspannung
1. Alten Zähler ablesen
   - Zählernummer scannen
   - Zählerstand
   - Foto des alten Zählers
2. Neuen Zähler einbauen
   - Zählernummer scannen
   - Zählerstand
   - Foto des neuen Zählers
   - Eichmarken und Plomben
```

## eligible

Asks [„Darf er?“](@/docs/eligibility.md) for the firm in the parties file. With
`--person` it asks about the file's person as well; without it a person in the
file is ignored. It prints „Ja.“, or „Nein:“ and one sentence per reason, then
„Frühestens ab …“ if waiting alone cures every reason.

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2028-01-12  # exit 1
Nein:
Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2027 abgelaufen.
```

`--json` prints the answer as one line:

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2028-01-12 --json  # exit 1
{"catalog":"sha256:9b70e7943c9c6e217cd12458c45a4b1e88452f83cb42b03bc17079b773aefafc","job":"zaehlerwechsel","on":"2028-01-12","eligible":false,"reasons":[{"code":"nachweis-expired","subject":"firm","nachweis":"installateurverzeichnis","scope":null,"until":"2027-12-31","from":null,"sentence":"Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2027 abgelaufen."}],"from":null}
```

## complete

Asks [„Ist es fertig?“](@/docs/completeness.md). It prints „Fertig.“ or „Noch
nicht fertig:“, then the sentence of each unmet item, then the sentence of each
mark.

```text
$ fieldlink complete catalog/example-msb --job zaehlerwechsel \
    --facts catalog/example-msb/facts.json --evidence catalog/example-msb/evidence-open.json  # exit 1
Noch nicht fertig:
Alten Zähler ablesen: Die gescannte Zählernummer passt nicht zum Auftrag.
Alten Zähler ablesen: ‚Zählerstand‘ fehlt für Zählwerk 1.8.2.
Neuen Zähler einbauen: ‚Foto des neuen Zählers‘ ist unscharf.
```

`--json` prints the answer as one line:

```text
$ fieldlink complete catalog/example-msb --job zaehlerwechsel \
    --facts catalog/example-msb/facts.json --evidence catalog/example-msb/evidence.json --json
{"catalog":"sha256:9b70e7943c9c6e217cd12458c45a4b1e88452f83cb42b03bc17079b773aefafc","job":"zaehlerwechsel","complete":true,"items":[],"marks":[]}
```

## job import

Sends a list, CSV as Excel writes it or XLSX, to a running service.
[Importing a list](@/docs/import.md) says how the file is read. With `--dry-run`
the rows are checked and nothing is stored; without it the rows that are ready
become jobs. The command prints one sentence, then only what needs a person: each
faulty row with its column and value, the postcodes no framework covers, and the
packages that were proposed.

```sh
fieldlink job import examples/field-work/liste.csv --server http://127.0.0.1:8080 --dry-run
```

```text
37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich.
Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf Ziffern. (4814)
Zeile 23, Spalte „Fällig bis“: Das Fälligkeitsdatum ist kein Kalendertag. (31.02.2027)
Zeile 31, Spalte „Auftragsnr.“: Die Auftragsnummer fehlt.
1 Auftrag liegt in 48231; dafür gibt es keinen Rahmenvertrag. Er landet im Eingang.
```

The status is 1, because three rows need attention.

`--server` is the service's address with scheme and port. `--token-env` names the
environment variable that holds the coordinator's
[token](@/docs/api.md#credentials-and-roles), so the token itself is never an
argument. Without it the command asks the service for a token, which only a
service in [development mode](@/docs/running.md#development-mode) gives.

## job why

Asks a running service which firm has a job and whether that firm may do it on
the job's due day. The job is named by the client's reference.

```sh
fieldlink job why PM-4711 --server http://127.0.0.1:8080
```

```text
Der Rahmenvertrag mit Elektro Meier GmbH deckt 48143 im Los ‚innenstadt‘ ab.
Ja: Elektro Meier GmbH darf die Arbeit am 15.12.2026 ausführen.
```

For a job [no framework covers](@/docs/frameworks.md#which-firm-does-a-job) it
prints that sentence and exits with 1. With a „Nein“ the reasons follow, one per
line. A reference the service does not know, and a service that does not answer,
exit with 2:

```text
Einen Auftrag mit der Nummer PM-9999 gibt es nicht.
```

```text
Der Dienst unter http://127.0.0.1:9 ist nicht erreichbar.
```

## job result

Prints the [result document](@/docs/result-document.md) of a submitted or failed
job. Redirect stdout to a file to preserve the exact bytes and check its digest.
Pass `--visit <VISIT_ID>` to retrieve the document named by an earlier event, including after rework.

```sh
fieldlink job result PM-4712 --server http://127.0.0.1:8080
```

A job without a result prints the sentence on standard error and exits with 1:

```text
Für diesen Auftrag gibt es noch kein Ergebnis.
```

A reference the service does not know, and a service that does not answer, exit
with 2. `--token-env` names the variable that holds the coordinator's or the
system's token.

## posting check

Compare an order, its exact visit results and event deliveries with independent
synthetic receiver records. Run the bundled examples from the repository root:

```sh
fieldlink posting check examples/field-work/receiver-conformance --expect
```

The default catalogue is `catalog/example-field-work`. Use `--catalog <DIR>` for
another reviewed catalogue. The checker reads the files named by `manifest.json`
in the trial directory. It validates the order against the single-job schema and
catalogue, then checks each result against its pinned shape and SHA-256 digest.
The report’s evidence tier is `rehearsal`. A delivery on its own leaves the
receiver action pending.

| Exit | Default | With `--expect` |
|---|---|---|
| 0 | Each case has a corroborated application, correction or declared no-change. | Every case has the expected verdict and counts for actions, deliveries and replays. |
| 1 | At least one case is pending, refused or inconsistent. | At least one verdict or count differs from its expectation. |
| 2 | The bundle, input contract, catalogue or command arguments cannot be processed. | The same errors apply. A missing case expectation also exits 2. |

Run the same command without `--expect` to see which actions were confirmed.
The example suite includes deliberate discrepancies, so this run exits 1. Add
`--json` for stable case and field aliases, digests and per-case counts.
`field-001` identifies the first declared field of that revision’s mapping.
Look up that field locally to investigate a discrepancy.

To add a case, give it a unique `case-NNN` ID, an order, and the ordered
revisions for that job. A revision names its visit, result bytes, mapping,
notifications and observed records. A mapping pins the catalogue, shape and
schema digest and names the intended receiver, environment, action and mapping
version. Each required field selects a result value by JSON Pointer and
compares it with a named field in the observation.

| Comparator | Match rule |
|---|---|
| `exact` | Nonblank strings match exactly, including leading zeros in opaque references. |
| `instant` | Both date-times identify the same instant, including fractional seconds. |
| `registers` | Match every register by code, unit and exact decimal reading. Register order and trailing decimal zeros may differ. |

Use plain files in a single trial directory. One run allows 100 cases, 100
mappings and 100 fields per mapping, up to 2 MiB per file and 32 MiB read in
total. The schemas used for verification are built into the CLI. [Result
documents and schema digests](@/docs/result-document.md#receiver-conformance)

## play

Walks a job of the sample list along the road on a service in
[development mode](@/docs/running.md#development-mode): taken by its firm,
submitted, accepted, and its week's statement sealed. `--until` names where it
stops: `taken`, `submitted`, `accepted` or `sealed`. The service moves its
simulated clock and runs its passes as the road needs; each step prints a block
with the clock and what happened. A state already reached prints „Schon
erreicht.“ and changes nothing. A service outside development mode exits with 2
and „Dieser Dienst ist nicht im Entwicklungsmodus.“

```sh
fieldlink play --until sealed --server http://127.0.0.1:8080
```

## record verify

Checks a [bundle](@/docs/record.md#the-bundle) without a network: the archive, every
file's digest, the signature and the key. The file is refused above 64 MB before
it is read. It prints the verdict, each failed check, the key's
[fingerprint](@/docs/keys.md#the-fingerprint) and the three answers.
With the sample bundle of the [verifier page](/pruefen/):

```sh
fieldlink record verify beispiel-akte.zip
```

```text
Gültig, aber mit dem Entwicklungsschlüssel signiert: nur zum Ausprobieren.
Schlüssel: 8eb7 5fb8 64d6 efe8 dbbc 3dd4 3355 c2d4
Durfte er? Ja: Elektro Meier GmbH und Jonas Keller durften am 19.11.2026 Zählerwechsel Strom ausführen.
Erledigt? Ja: eingereicht am 19.11.2026, abgenommen am 03.12.2026 (Frist abgelaufen).
Was ist geschuldet? 38,50 €, Abrechnung KW 49/2026, abgeschlossen am 11.12.2026, zahlbar bis 25.12.2026.
```

The same bundle with one byte of a photo changed exits with 1:

```sh
fieldlink record verify beispiel-akte-veraendert.zip
```

```text
Ungültig: Die Prüfsumme von photos/sha256-4438…814b.jpg stimmt nicht.
  ✗ photos/sha256-4438…814b.jpg: Die Prüfsumme von photos/sha256-4438…814b.jpg stimmt nicht.
Schlüssel: 8eb7 5fb8 64d6 efe8 dbbc 3dd4 3355 c2d4
```

`--keys` takes the service's published keys document
(`/.well-known/fieldlink-keys.json`, saved as a file), a fingerprint or a public
key; the verdict then says whether the key is one of them, and a key that is
not exits with 1. Without `--keys` the verdict warns that the key is not
compared and prints its fingerprint to compare by hand; `--require-published`
exits with 1 unless the key is a published one. `--json` prints the verdict as
the [verifier page](/pruefen/) computes it, field for field.

## record export

Downloads a job's bundle from a running service and writes it to `--out`, which
must not exist yet. The job is named by its reference, or `--last` takes the most
recently submitted one. `--token-env` names the variable that holds the
coordinator's or the system's token; in development mode the command asks the
service for one.

```sh
fieldlink record export PM-4712 --server http://127.0.0.1:8080 --out record-PM-4712.zip
```

## record keygen

Writes a new [signing key file](@/docs/keys.md#the-key-file) with mode 0600 and
prints its fingerprint. An existing file is never overwritten.

```sh
fieldlink record keygen --out /etc/fieldlink/signing.key
```

## Refusals and errors

A refused input prints its sentence and code on standard error and exits with 2:

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2027-02-30  # exit 2
Das Datum ist kein Kalendertag in der Form JJJJ-MM-TT. [invalid-input]
```

```text
$ fieldlink catalog show catalog/example-msb heizung  # exit 2
Den Auftragstyp ‚heizung‘ gibt es nicht. [unknown-job]
```

With `--json`, standard output is one JSON document in every case: the answer,
`{"refused":{…}}` for a refusal, or `{"errors":[…]}` for a catalogue that does not
compile.

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2027-02-30 --json  # exit 2
{"refused":{"code":"invalid-input","sentence":"Das Datum ist kein Kalendertag in der Form JJJJ-MM-TT."}}
```

A file or directory that cannot be read is refused in the same form, with the code
`unreadable` and the path in the sentence:

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/missing.json --on 2027-01-12 --json  # exit 2
{"refused":{"code":"unreadable","sentence":"catalog/example-msb/missing.json: Die Datei ist nicht lesbar."}}
```

| `unreadable` | Sentence, after the path |
|---|---|
| a directory | Das ist kein lesbares Verzeichnis. |
| a file | Die Datei ist nicht lesbar. |
| | Die Datei ist kein UTF-8-Text. |
| a symbolic link | Die Verknüpfung führt aus dem Katalogverzeichnis hinaus oder ins Leere. |

## What is read

In a catalogue directory only `.toml` files are opened, at most eight directories deep. A
file above 256 KiB is refused before it is opened (`limit-file-size`). A symbolic link may point at a
file inside `<DIR>`; one that leaves it, or leads nowhere, is an error that names
the link. No message prints a file's content beyond the offending key or id.

```text
$ fieldlink catalog check catalog/missing  # exit 2
catalog/missing: Das ist kein lesbares Verzeichnis. [unreadable]
```
