+++
title = "Importing a list"
description = "A spreadsheet becomes jobs: CSV as German Excel writes it or XLSX, the header mapping and how it is remembered, the dry run, the error list, idempotency and the limits."
weight = 56

[extra]
group = "The service"
head_title = "Importing a list: CSV and XLSX, mapping, dry run and errors"
+++

A rollout usually starts as a spreadsheet exported from the client's own system:
one row per job, with German headers. The import turns each row into a
[job document](@/docs/job-document.md) and checks it by the same rules as a
document sent over the interface. Nothing is stored before the commit.

{{ <screenshot
  name="import-check"
  alt="The import check of the coordinator's screen. A headline says 37 of 40 rows are ready and 3 need attention. Below it, three errors each name the row, the column and the value: a postcode with four digits, the date 31.02.2027 that does not exist, and a missing order number. Buttons import the 37 jobs or download the list of errors."
  caption="The check of the sample list. <span lang=\"de\">„37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich.“</span>" /> }}

From the terminal, against a service [in development mode](@/docs/running.md):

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

Without `--dry-run` the 37 rows become jobs:

```text
37 Aufträge importiert. 3 Zeilen brauchen dich.
Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf Ziffern. (4814)
Zeile 23, Spalte „Fällig bis“: Das Fälligkeitsdatum ist kein Kalendertag. (31.02.2027)
Zeile 31, Spalte „Auftragsnr.“: Die Auftragsnummer fehlt.
1 Auftrag liegt in 48231; dafür gibt es keinen Rahmenvertrag. Er landet im Eingang.
Paket vorgeschlagen: 36 Zählerwechsel Strom · Elektro Meier GmbH
```

The three faulty rows stay out; correct them in the list and import it again.

## The steps

| Step | Request | What it does |
|---|---|---|
| Upload | `POST /api/v1/arrivals` | Reads the file from the multipart field `file` and proposes a mapping. |
| Map | `PUT /api/v1/arrivals/{id}/mapping` | Confirms which column holds which field. |
| Check | `POST /api/v1/arrivals/{id}/check` | The dry run: says what would become of each row and stores nothing. |
| Error list | `GET /api/v1/arrivals/{id}/errors.csv` | The rows that need attention, as a spreadsheet. |
| Commit | `POST /api/v1/arrivals/{id}/commit` | Imports the rows that are ready, in one transaction, and proposes [packages](@/docs/packages.md). |

All of them need the coordinator's
[role](@/docs/api.md#credentials-and-roles). `fieldlink job import` uploads, then
checks or commits with the mapping the upload proposed.

## The file

What a file is, is decided by its content, not its name.

**CSV as German Excel writes it.** Cells are separated by `;`, a tab or `,`,
whichever the first line holds most of outside quotes. The text is UTF-8, with or
without a byte-order mark, or else Windows-1252, which German Excel writes unless
asked for UTF-8. A quoted cell may contain the separator and line breaks.

**XLSX.** The first visible sheet is read. A number is taken as the spreadsheet
shows it, a date cell as `YYYY-MM-DD`.

In both, the first row that is not empty holds the headers, and every row keeps
the number the spreadsheet shows for it, so a fault names the row a person finds.
Two columns with the same header are refused.

A cell is read as a person would read it:

- Spaces around a value do not count.
- `31.01.2027` and `31.1.27` are dates.
- A postcode that XLSX stored as a number has lost its leading zero: `1067` is
  read as `01067`.
- A combined address is split at the last space before a digit: „Straße des 17.
  Juni 135“ is that street and `135`, „Hauptstraße 12 a“ has the number `12 a`.
- A register cell lists [codes](@/docs/job-document.md#registers) separated by
  `;`, `,` or spaces, each optionally followed by its unit: `1.8.1, 1.8.2` or
  `1.8.0 kWh`. Without a unit a register counts `kWh`.
- A long number that the spreadsheet turned into `1,23E+13` has lost its digits.
  As a reference, a serial or an asset it is the fault `scientific-notation`.

## The mapping

A column is mapped to one of these fields, or to `ignore`:

| Field | Label | Recognised headers, among others |
|---|---|---|
| `reference` | Auftragsnummer | Auftragsnr., Auftrag, Bestellnummer, Referenz, Meldung |
| `type` | Auftragstyp | Auftragsart, Typ |
| `street` | Straße | Str. |
| `house_number` | Hausnummer | Hausnr., Hnr., Nr. |
| `street_and_number` | Straße und Hausnummer | Adresse, Anschrift |
| `addition` | Zusatz | Hausnummernzusatz |
| `postcode` | PLZ | Postleitzahl |
| `town` | Ort | Stadt, Wohnort |
| `customer` | Kunde | Kundenname, Name, Anschlussnutzer |
| `serial` | Zählernummer | Zählernr., Zähler, Gerätenummer, Seriennummer |
| `install` | Einzubauen | Einbau, Neuer Zähler |
| `registers` | Zählwerke | OBIS, Register |
| `not_before` | Frühestens ab | Frühestens, Nicht vor, Startdatum |
| `due` | Fällig bis | Fällig, Fälligkeit, Termin, Enddatum |
| `asset` | Mess- oder Marktlokation | Messlokation, MeLo, Marktlokation, MaLo |

The label is the field's name on the screen. As a header it is recognised too.
Headers are compared in lower case, with `ä ö ü ß` written out and without
spaces, dots, hyphens, underscores and slashes: „Auftrags-Nr.“ is
`auftragsnr`. Of two columns recognised as one field, the first is taken. The
upload of the sample list answers with its proposal (shortened here):

```json
{"id":"01a1f5fe-decd-7766-bf16-e4335b4db8bf","source":"sheet","file_name":"liste.xlsx","rows":40,"mapping":{"0":"reference","1":"street","2":"house_number","3":"postcode","4":"town","5":"customer","6":"serial","7":"registers","8":"due"},"mapping_remembered":false,"job_type":"zaehlerwechsel","missing_required":[],"state":"open"}
```

`missing_required` names the fields that still need a column. Always required are
`reference`, `postcode`, `town`, `customer` and `due`, and `street` and
`house_number` unless `street_and_number` is mapped. `type` is required unless
`job_type` names one job type for every row; it is preset when the catalogue has
only one. With a job type chosen for the list, `serial` is required if that job
type compares a scan with the serial, and `registers` if it reads each register
and states none itself.

```json
{ "mapping": { "0": "reference", "1": "street", "2": null, "9": "ignore" }, "job_type": "zaehlerwechsel" }
```

**A confirmed mapping is remembered** under a digest of the normalised headers in
their order. The next file with the same headers gets that mapping instead of a
proposal, and `mapping_remembered` is `true`. A field mapped to two columns is
refused (`field-mapped-twice`), and so is a check or commit while a required
column is missing (`unmapped-required-column`).

## The dry run

The check answers in the shape of the
[documents' result](@/docs/job-document.md#sending-documents). An entry of `rows`
names its `row`, and each fault the column it comes from:

```json
{
  "row": 12,
  "reference": "PM-4721",
  "outcome": "refused",
  "covered": false,
  "faults": [
    {
      "field": "/site/postcode",
      "column": 3,
      "header": "PLZ",
      "value": "4814",
      "code": "invalid-postcode",
      "sentence": "Die Postleitzahl hat fünf Ziffern."
    }
  ]
}
```

`column` counts from 0, and `value` is the cell, shortened to 60 characters. After
a check no job, package or event exists.

## The error list

`errors.csv` is made for the person who corrects the list in Excel: UTF-8 with a
byte-order mark, `;` between cells, the original columns of every row that needs
a fault plus `Zeile` and `Fehler`. A row whose job already exists is not in it.

```text
Auftragsnr.;Straße;Hausnr.;PLZ;Ort;Kunde;Zählernummer;Zählwerke;Fällig bis;Zeile;Fehler
PM-4721;Hauptstraße;31;4814;Musterstadt;K. Kleine-Bley;1ESY1160202646;1.8.1, 1.8.2;15.12.2026;12;PLZ: Die Postleitzahl hat fünf Ziffern.
PM-4732;Bahnhofstraße;25;48145;Musterstadt;V. Vennemann;1ESY1160289755;;31.02.2027;23;Fällig bis: Das Fälligkeitsdatum ist kein Kalendertag.
;Lindenallee;41;48147;Musterstadt;D. Deitermann;1ESY1160353107;;31.01.2027;31;Auftragsnr.: Die Auftragsnummer fehlt.
```

A cell that a spreadsheet would run as a formula (it begins with `=`, `+`, `-` or
`@`) is written with a leading `'`. The check lists at most 500 rows and says
`"truncated": true` beyond that; the error list has all of them.

Besides the [faults of a document](@/docs/job-document.md#faults), a row can have
`scientific-notation`, and a mapping `unmapped-required-column` and
`field-mapped-twice`:

| Code | Sentence |
|---|---|
| `scientific-notation` | Die Zählernummer steht in Exponentialschreibweise. Bitte die Spalte als Text formatieren und die Liste erneut exportieren. |
| `unmapped-required-column` | Für ‚Fällig bis‘ fehlt noch eine Spalte. |
| `field-mapped-twice` | ‚PLZ‘ ist mehr als einer Spalte zugeordnet. |

## The commit

The commit imports the rows that are ready in one transaction: the jobs, their
history, their events and the proposed packages exist together or not at all. Rows
with faults stay out and do not hold back the others.

**Importing twice creates nothing twice.** The job's key is the client's
reference:

- A row whose reference is stored with the same content is `existing`.
- A row whose reference is stored with other content is a `conflict`; the stored
  job stays as it is.
- Of two rows with one reference in a file, the first is the job.
- A second commit of the same upload answers with the counts of the first.

The sample list imported a second time:

```text
0 Aufträge importiert. 3 Zeilen brauchen dich.
37 sind schon vorhanden.
Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf Ziffern. (4814)
Zeile 23, Spalte „Fällig bis“: Das Fälligkeitsdatum ist kein Kalendertag. (31.02.2027)
Zeile 31, Spalte „Auftragsnr.“: Die Auftragsnummer fehlt.
```

Once committed, an upload keeps its counts and drops its rows; a check or an
error list then needs the file uploaded again (`wrong-state`).

## Limits

A file beyond a limit is refused as a whole, with the code `limit` and a sentence
that names the limit.

| Limit | Sentence |
|---|---|
| 20 MB per file | Die Datei ist größer als 20 MB. Bitte die Liste teilen und die Teile einzeln importieren. |
| 200 MB unpacked, for XLSX | Die Datei ist entpackt größer als 200 MB. Bitte nur das Tabellenblatt mit der Liste als eigene Datei speichern. |
| 20,000 rows, the header included | Die Liste hat mehr als 20.000 Zeilen. Bitte die Liste teilen und die Teile einzeln importieren. |
| 60 columns | Die Liste hat mehr als 60 Spalten. Bitte nur die benötigten Spalten exportieren. |
| 500 characters per cell | In Zeile … hat eine Zelle mehr als 500 Zeichen. |

A file that is no table, such as a picture or a PDF, is `unsupported-file`: „Die
Datei ist keine Tabelle. Angenommen werden CSV aus Excel und XLSX.“ A file
without a header row is `invalid-input`. An upload that is never committed is
forgotten after seven days.
