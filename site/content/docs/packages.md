+++
title = "Packages and offers"
description = "A package from proposal to call-off to the firm's answer: eligibility for the last due day, the offer e-mail and page, what they show and withhold, the deadline and the Eingang."
weight = 58

[extra]
group = "The service"
head_title = "Packages and offers: call-off, the firm's answer and the deadline"
+++

A firm does not take single jobs. It takes a **package** (<span lang="de">Paket</span>
on screen): the jobs of one job type that one arrival brought for one firm, a few
dozen meter exchanges in neighbouring streets. Calling a package off (**Abruf**)
under the
[framework](@/docs/frameworks.md) is the offer; the firm answers from a link.

{{ <screenshot
  name="paket"
  alt="A package's page on the coordinator's screen: 36 meter exchanges for Elektro Meier GmbH, due by 31.01.2027. A table lists 14 streets with the number of jobs in each. A panel headed Darf die Firma? shows a green check and Ja, checked for 31.01.2027, above the button Abrufen, which calls the package off."
  caption="A package of 36 meter exchanges in 14 streets. <span lang=\"de\">„Darf die Firma?“ „Ja“</span>, checked for the last day a job is due." /> }}

## The states

| State | Label | Meaning |
|---|---|---|
| `proposed` | Vorgeschlagen | Formed when jobs arrived; waiting for its call-off. |
| `offered` | Abgerufen | Called off to its firm, waiting for the answer. |
| `taken` | Angenommen | The firm took it; its jobs are `placed`. |
| `unplaced` | Offen | The firm cannot take it, or did not answer in time. It can be called off again. |

```text
proposed ──call-off──▶ offered ──take────────────────▶ taken
                          │
                          └──decline, or no answer──▶ unplaced ──call-off──▶ offered
```

Every change is one transaction: the package, the state of each of its jobs, one
history entry per job and the [events](@/docs/api.md#events) exist together or
not at all.

## Proposed

An import or a request of documents proposes one package for each firm and job type
among the jobs it created. Jobs
[no framework covers](@/docs/frameworks.md#which-firm-does-a-job) get none.

Jobs that an asset register [requested](@/docs/work-requests.md#packages-by-plan) under
one plan, due in the same month, join one proposed package until it is called off; the
package shows the `plan`.

A package carries a summary, and the summary is all a firm may know before it takes
the package: the job type, the number of jobs, the postcodes, the streets with the
number of jobs in each, the earliest `not_before` and the last due day, the unit
prices and the payment term. It has no place for a house number, a customer's
name, a serial, a reference or an asset.

A [cancelled](@/docs/job-document.md#the-states-of-a-job) job does not count:
the summary is made again from the jobs that are left. A cancellation never
fails for what else is in its package. A package whose jobs are all cancelled cannot
be called off: it is left out of the list of packages and of the Eingang, and its
offer link leads nowhere.

## The call-off

`POST /api/v1/packages/{id}/call-off` offers a `proposed` or `unplaced` package to its
firm. In one transaction it

1. decides [„Darf er?“](@/docs/eligibility.md) for the firm, **on the last day a
   job of the package is due**, and refuses if the answer is no;
2. sets the answer deadline: the framework's `answer_within_working_days` after
   today, to the end of that day in Europe/Berlin. Saturdays, Sundays and the
   public holidays of the Auftraggeber's Bundesland are not counted;
3. makes the answer link and writes the offer e-mail to the firm's address;
4. moves the package and its jobs to `offered`.

The firm must be allowed to work for as long as the package runs, so the day asked
about is the last due day, not today. The question is asked about the firm, not
about a person: which Monteur goes is open at the call-off. The decision is taken here
again, whatever a screen showed before. A package with a job due after the firm's
entry in the Installateurverzeichnis runs out:

```json
{
  "code": "not-eligible",
  "detail": "Elektro Meier GmbH darf diese Arbeit am 31.01.2028, dem letzten Fälligkeitstag, nicht ausführen.",
  "faults": [
    {
      "code": "nachweis-expired",
      "field": "firm/installateurverzeichnis",
      "sentence": "Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2027 abgelaufen."
    }
  ],
  "status": 409,
  "title": "Nicht berechtigt",
  "type": "https://fieldlink.dev/problems/not-eligible"
}
```

`GET /api/v1/packages/{id}` shows the same answer beforehand as `eligibility`, with
the package's `history`. The package records the versions of the catalogue and of the
framework it was called off under.

## The offer e-mail

Called off on Thursday, 19 November 2026 with five working days to answer, the
sample package is written to `auftrag@elektro-meier.example` under the subject „36
Zählerwechsel Strom in 48143–48151 – Antwort bis 26.11.2026“:

```text
Stadtwerke Musterstadt

36 Zählerwechsel Strom
48143–48151 · bis 31.01.2027

38,50 €  je erledigtem Auftrag
12,00 €  je Fehlfahrt
Zahlung: 14 Tage nach Wochenabrechnung

Wo
  48143  Am Markt: 3 Aufträge
  48143  Hauptstraße: 5 Aufträge
  48143  Rosenstraße: 1 Auftrag
  48145  Bahnhofstraße: 4 Aufträge
  48145  Gartenweg: 2 Aufträge
  48147  Kanalstraße: 3 Aufträge
  48147  Lindenallee: 3 Aufträge
  48149  Kirchplatz: 2 Aufträge
  48149  Mühlenweg: 2 Aufträge
  48149  Schulstraße: 3 Aufträge
  48151  Am Stadtgraben: 3 Aufträge
  48151  Goethestraße: 1 Auftrag
  48151  Uhlandstraße: 1 Auftrag
  48151  Wiesengrund: 3 Aufträge

Antwort bis Do, 26.11.2026

Paket ansehen und antworten:
http://127.0.0.1:8080/a/wseg00Lmtzpk0wA28TNFq-8Y-HUSqkRPfowr32_LMys

Über den Link könnt ihr das Paket annehmen oder absagen. Adressen und Namen zeigt die Seite, sobald ihr angenommen habt.
```

The e-mail is written from the summary, so it cannot hold an address or a name.
It has the same text as an HTML part, with the link as a button.

The e-mail goes to the outbox in the transaction of the call-off, and the
[mail server](@/docs/running.md#configuration) gets it from there. A send that
fails for now is tried again every half minute. After ten failures, a refusal the
mail server calls final, or the answer deadline, the service gives up: the package
becomes `unplaced` with the reason `mail-not-sent` („E-Mail nicht zustellbar“),
its link is removed, and the Eingang offers to call it off again. The body is
erased from the database once the e-mail is sent or given up, because it holds
the link. [Development mode](@/docs/running.md#development-mode) runs without a
mail server and shows the outbox at `/dev/mail`.

## The offer page

The link `<public_url>/a/<key>` is the firm's whole access: no account, no
password. The key is 256 random bits; the database keeps only its SHA-256 digest.
A package has one live link, and calling it off again replaces it.

{{ <screenshot
  name="offer"
  width={640}
  alt="The firm's offer page on a phone, sent by Stadtwerke Musterstadt: 36 meter exchanges, due by 31.01.2027. It states 38,50 € per finished job, 12,00 € per wasted trip and payment 14 days after the weekly statement, lists the first four streets, and ends with the answer deadline and one button, Paket annehmen."
  caption="The offer as the firm sees it, with one button: <span lang=\"de\">„Paket annehmen“</span>." /> }}

| Request | What it does |
|---|---|
| `GET /api/v1/offers/{key}` | Shows the offer. It never changes anything, however often and by whatever program it is read: a mail scanner that follows the link takes nothing. |
| `POST /api/v1/offers/{key}/take` | Takes the package. Its jobs are `placed` with the firm. |
| `POST /api/v1/offers/{key}/decline` | Says that the firm cannot take it, with a reason. |

**Before the take** the page shows the summary and the deadline, as the e-mail
does. **After the take** the answer also has `jobs`: street, house number,
addition, postcode, town, the customer's name, the meter's serial and the due
moment of each placed job. The link shows the jobs until 14 days after the
package's last due day; from then on the answer has no `jobs`, only that the package
was taken and when.

```json
{"state":"taken","answered_at":"2026-11-19T07:00:40Z","jobs":36,"first":{"street":"Am Markt","house_number":"1","addition":null,"postcode":"48143","town":"Musterstadt","customer_name":"E. Engelke","serial":"1ESY1160155132","due":"2027-01-31"}}
```

(The take's answer, shortened to its state, the number of its jobs and the first
of them.)

An answer must come from the offer's own page: the request needs
`Sec-Fetch-Site: same-origin`, or an `Origin` equal to the service's
`public_url`. A link on another site or in a mail cannot take a package:

```json
{"code":"forbidden","detail":"Annehmen und Absagen geht nur von der Seite des Angebots aus.","status":403,"title":"Nicht erlaubt","type":"https://fieldlink.dev/problems/forbidden"}
```

A decline names one reason of a fixed list, and `other` needs a `note` of at most
500 characters:

| `reason` | Label |
|---|---|
| `no-capacity` | Keine Kapazität |
| `outside-area` | Außerhalb unseres Gebiets |
| `price` | Der Preis passt nicht |
| `other` | Anderes |

A package is answered once. A second answer, or one after the deadline, is
`wrong-state`: „Dieses Paket ist schon beantwortet oder die Antwortfrist ist
abgelaufen.“ Every key that leads nowhere gets the same `404`, „Diesen Link gibt
es nicht (mehr).“

## The deadline

An offer can be answered until the end of its last day in Europe/Berlin.
`answer_due` is that end as an instant, the first that is too late: for
„Antwort bis 26.11.2026“ it is `2026-11-26T23:00:00Z`. An offer that is not
answered by then becomes `unplaced` with the reason `no-answer`, and so do its
jobs. The service looks every half minute; an answer that arrives after the
deadline is refused even before that. A package called off
on 19 November and not answered, read on the 27th:

```json
{"state":"unplaced","state_label":"Offen","reason":{"code":"no-answer","label":"Keine Antwort bis 26.11.2026"},"answered_at":"2026-11-27T07:01:08Z","history":[{"at":"2026-11-19T07:00:55Z","state":"proposed","cause":"proposed","label":"Vorgeschlagen"},{"at":"2026-11-19T07:01:08Z","state":"offered","cause":"called-off","label":"Paket abgerufen"},{"at":"2026-11-27T07:01:08Z","state":"unplaced","cause":"no-answer","label":"Keine Antwort der Firma"}]}
```

## Eingang

The Eingang (inbox) lists what needs a person, each with its reason and one
action. `GET /api/v1/inbox` is empty when there is nothing to do.

| `kind` | When | Action |
|---|---|---|
| `package-unplaced` | A firm declined a package or did not answer. | „Erneut abrufen“: call it off again. |
| `jobs-uncovered` | Jobs lie in a postcode no framework covers, one entry per postcode. | „Aufträge zeigen“: show them. |

```json
{"kind":"package-unplaced","title":"1 Zählerwechsel Strom · Elektro Meier GmbH","reason":"Keine Antwort bis 26.11.2026.","since":"2026-11-27T07:01:08Z","package_id":"01a1f5ff-667f-71b2-8775-b09e78bcf47a","count":1,"action":{"label":"Erneut abrufen","kind":"call-off"}}
{"kind":"jobs-uncovered","title":"1 Auftrag ohne Rahmenvertrag","reason":"Kein Rahmenvertrag deckt 48231 ab.","since":"2026-11-19T07:00:12Z","postcodes":["48231"],"count":1,"action":{"label":"Aufträge zeigen","kind":"show-jobs"}}
```
