+++
title = "Getting started"
description = "Two paths: five minutes on the command line with the sample catalogue, or run the service and walk a job from a spreadsheet to a firm's answer."
weight = 10

[extra]
group = "Start"
head_title = "Getting started with fieldlink"
+++

fieldlink is in pre-release development. The sample firms and orders are fictional.
The mixed catalogue includes two meter exchanges, fibre repair, energy-system commissioning
and site inspection. Check all five with `fieldlink catalog check catalog/example-field-work`.

Nothing to install? Open the **[playground](@/playground.md)**: the same code,
compiled to WebAssembly, with the sample job type ready to edit.

There are two paths from here. [The command line](#1-check-the-sample-catalogue)
needs a Rust toolchain and no service: a catalogue of job types and the two
questions about a job. [The service](#run-the-service-and-walk-the-first-job)
needs Docker and Node as well: a list of jobs becomes a package that a firm takes.

For the command line you need a Rust toolchain. Clone the repository and install
the `fieldlink` binary from it:

```text
git clone https://github.com/hupe1980/fieldlink
cd fieldlink
cargo install --path crates/fieldlink
```

Every command below runs from the repository root. What `fieldlink` prints is
German, because it is what a coordinator or a Monteur reads.

## 1. Check the sample catalogue

`catalog/example-msb` is a catalogue with one job type, a meter exchange
(„Zählerwechsel Strom“), and its golden tests. `catalog check` compiles it and
runs them:

```text
$ fieldlink catalog check catalog/example-msb
Katalog ‚Beispielkatalog Messstellenbetrieb‘ 9b70e7943c9c: 1 Auftragstyp, 23 Tests bestanden.
```

The twelve hex digits are the catalogue's version, derived from its content.

## 2. Break a golden test

A golden test states inputs and the expected answer. In
`catalog/example-msb/tests/eligibility.toml`, claim that an expired entry is
reported as missing:

```diff
--- catalog/example-msb/tests/eligibility.toml
-expect = { eligible = false, because = ["firm/installateurverzeichnis: nachweis-expired"] }
+expect = { eligible = false, because = ["firm/installateurverzeichnis: nachweis-missing"] }
```

The check names the test, what it expected („erwartet“) and what the catalogue
answers („tatsächlich“), and exits with status 1:

```text
$ fieldlink catalog check catalog/example-msb  # exit 1
Test ‚expired-register-entry‘ weicht ab.
erwartet: nein
  firm/installateurverzeichnis: nachweis-missing
tatsächlich: nein
  firm/installateurverzeichnis: nachweis-expired
```

Undo the change before you go on.

## 3. Ask „Darf er?“

May Elektro Meier GmbH and its Monteur exchange a meter on 12 January 2027?
`parties.json` holds their Nachweise:

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2027-01-12 --person
Ja.
```

A year later the firm's entry in the Installateurverzeichnis has run out. The
answer says so, and the exit status is 1 for „Nein“:

```text
$ fieldlink eligible catalog/example-msb --job zaehlerwechsel \
    --parties catalog/example-msb/parties.json --on 2028-01-12 --person  # exit 1
Nein:
Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2027 abgelaufen.
```

## 4. Ask „Ist es fertig?“

`evidence.json` is what a visit recorded; `facts.json` is what the job brought
with it (the meter's serial and its registers):

```text
$ fieldlink complete catalog/example-msb --job zaehlerwechsel \
    --facts catalog/example-msb/facts.json --evidence catalog/example-msb/evidence.json
Fertig.
```

`evidence-open.json` is a visit with the wrong meter scanned, one register not
read and an unsharp photo. Each is named with its step, in the order of the steps:

```text
$ fieldlink complete catalog/example-msb --job zaehlerwechsel \
    --facts catalog/example-msb/facts.json --evidence catalog/example-msb/evidence-open.json  # exit 1
Noch nicht fertig:
Alten Zähler ablesen: Die gescannte Zählernummer passt nicht zum Auftrag.
Alten Zähler ablesen: ‚Zählerstand‘ fehlt für Zählwerk 1.8.2.
Neuen Zähler einbauen: ‚Foto des neuen Zählers‘ ist unscharf.
```

## 5. Open the playground

The [playground](@/playground.md) shows the job type as the Monteur's steps.
Edit a label or a requirement on the left, fill in the visit in the middle, and
both answers follow.

## Run the service and walk the first job

The service, `fieldlinkd`, stores jobs, groups them into packages for the
contracted firms and offers each package to its firm. Besides the Rust toolchain
you need [`just`](https://just.systems), Docker and Node.

```sh
just web-install
just dev
```

`just dev` starts PostgreSQL in Docker, builds the screens and runs the service
in [development mode](@/docs/running.md#development-mode): the sample Stadtwerk
with one contracted firm, a clock that starts on 19 November 2026, and an outbox
instead of a mail server. Open <http://127.0.0.1:8080/dev>.

The default development catalogue includes postal work and unattended sites.
Open the mixed examples under `examples/field-work`. Each JSON file is one job.
For example, submit a repair to a running development instance:

```sh
TOKEN=$(curl -fsS 'http://127.0.0.1:8080/api/v1/dev/session?role=coordinator' | jq -r .token)
jq -s '{documents: .}' examples/field-work/telco-repair.json |
  curl --fail-with-body -sS -H "Authorization: Bearer $TOKEN" \
    -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:8080/api/v1/jobs
```

If another local service occupies the default PostgreSQL port, set
`FIELDLINK_POSTGRES_PORT` to an unused port for both `just dev` and `just test-db`.

The page, „Der Weg eines Auftrags“, walks one list in ten steps. Each button uses
the public interface and then shows the `curl` and `fieldlink` commands that do
the same.

1. **Beispielliste prüfen.** The sample list of 40 rows is checked and nothing is
   stored: 37 rows are ready, three have a fault, each named with its row, column
   and value. [Importing a list](@/docs/import.md)
2. **Importieren.** The 37 rows become jobs. 36 lie in the firm's postcodes and
   form one proposed package; one lies outside every framework and waits in the
   Eingang. [Firms and frameworks](@/docs/frameworks.md)
3. **Paket abrufen.** The call-off decides whether the firm may do the work on
   the last due day, sets the answer deadline and writes the offer e-mail.
   [Packages and offers](@/docs/packages.md#the-call-off)
4. **E-Mail lesen.** The outbox shows the e-mail as the firm reads it: the job
   type, the count, the streets, the prices and the deadline, and no address or
   name.
5. **Als Firma annehmen.** The link of the e-mail opens the firm's offer page.
   Taking the package places its jobs with the firm, and only now does the page
   show addresses and names.
6. **Zurück zur Koordination.** The package is taken, 36 jobs are placed, and the
   [events](@/docs/api.md#events) record each change.
7. **Abo für den Testempfänger anlegen.** A subscription sends job and visit
   events to the service's own test receiver. Its secret is shown once, and a
   test event is delivered. [Webhooks](@/docs/webhooks.md)
8. **Als Firma: Jonas einladen und die Hauptstraße zuteilen.** As the firm's
   office: a link for Jonas Keller, and the five jobs of Hauptstraße assigned to
   him for today. [The firm's workspace and the field app](@/docs/field-app.md)
9. **Als Monteur: Zähler tauschen.** The field app opens as on a phone. Scan the old
   meter, enter the readings, take the photos from the sample pictures, and
   submit. The blurred sample shows what a photo that is not sharp costs.
   [The visit](@/docs/visit.md), [Photo checks](@/docs/photo-checks.md)
10. **Ergebnis ist draußen.** The test receiver shows the signed event of the
    submitted job, and the page the [result document](@/docs/result-document.md).

The same road from a second terminal, with the service running:

```sh
fieldlink job import examples/field-work/liste.csv --server http://127.0.0.1:8080
```

```text
37 Aufträge importiert. 3 Zeilen brauchen dich.
Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf Ziffern. (4814)
Zeile 23, Spalte „Fällig bis“: Das Fälligkeitsdatum ist kein Kalendertag. (31.02.2027)
Zeile 31, Spalte „Auftragsnr.“: Die Auftragsnummer fehlt.
1 Auftrag liegt in 48231; dafür gibt es keinen Rahmenvertrag. Er landet im Eingang.
Paket vorgeschlagen: 36 Zählerwechsel Strom · Elektro Meier GmbH
```

```sh
fieldlink job why PM-4711 --server http://127.0.0.1:8080
```

```text
Der Rahmenvertrag mit Elektro Meier GmbH deckt 48143 im Los ‚innenstadt‘ ab.
Ja: Elektro Meier GmbH darf die Arbeit am 15.12.2026 ausführen.
```

Once step 9 has submitted PM-4712, `fieldlink job result PM-4712 --server
http://127.0.0.1:8080` prints its [result document](@/docs/result-document.md).

„Von vorn“ on the page empties everything, and the bar of the development pages
moves the clock forward, which lets an answer deadline pass.

## Play the road to a sealed statement and check the record

`fieldlink play` walks the rest of the road in one command: the job is
submitted, its acceptance date passes without an objection, and the week's
statement is sealed. The service moves its simulated clock as it goes.

```sh
fieldlink play --until sealed --server http://127.0.0.1:8080
```

```text
── Eingereicht · 2026-11-19T07:00:04Z ──
Jonas Keller hat PM-4712 am 19.11.2026 um 08:00 eingereicht. Alle Nachweise sind da.
Abnahme bis 03.12.2026: 10 Arbeitstage in Nordrhein-Westfalen.
Erwartet: 38,50 € in der Abrechnung KW 49/2026, zahlbar bis 25.12.2026.

── Abnahme abgewartet · 2026-12-03T23:05:00Z ──
Uhr auf 04.12.2026, 00:05 gestellt.
PM-4712 gilt seit dem 03.12.2026 als abgenommen: Die Frist lief ohne Mangel ab.

── Abrechnung abgeschlossen · 2026-12-10T23:05:00Z ──
Uhr auf 11.12.2026, 00:05 gestellt.
Abrechnung KW 49/2026 für Elektro Meier GmbH abgeschlossen: 1 Posten, 38,50 €, zahlbar bis 25.12.2026.
```

Then download the job's [record](@/docs/record.md) as a signed bundle and check it,
on the command line or by dropping it on the [verifier page](/pruefen/), which
sends nothing anywhere:

```sh
fieldlink record export PM-4712 --server http://127.0.0.1:8080 --out record.zip
fieldlink record verify record.zip
```

```text
Gültig, aber mit dem Entwicklungsschlüssel signiert: nur zum Ausprobieren.
Schlüssel: 8eb7 5fb8 64d6 efe8 dbbc 3dd4 3355 c2d4
Durfte er? Ja: Elektro Meier GmbH und Jonas Keller durften am 19.11.2026 Zählerwechsel Strom ausführen.
Erledigt? Ja: eingereicht am 19.11.2026, abgenommen am 03.12.2026 (Frist abgelaufen).
Was ist geschuldet? 38,50 €, Abrechnung KW 49/2026, abgeschlossen am 11.12.2026, zahlbar bis 25.12.2026.
```

`just first-job` runs this whole road against a fresh database and service and
prints the seconds of each step.

## Where next

- [The job document](@/docs/job-document.md) and
  [the HTTP interface](@/docs/api.md): send jobs from your own system.
- [Running the service](@/docs/running.md): configuration, and what changes
  outside development mode.
- [The catalogue](@/docs/catalogue.md): write a job type of your own.
- [„Darf er?“](@/docs/eligibility.md) and [„Ist es fertig?“](@/docs/completeness.md):
  the rules behind each answer, and the Rust API.
- [Golden tests](@/docs/golden-tests.md): pin the answers you rely on.
