+++
title = "The visit"
description = "A visit from its start to its end: submitted with complete evidence, ended with an outcome and its reason, who is responsible, a customer's dispute, how many attempts a job has, and what a cancel does meanwhile."
weight = 60

[extra]
group = "The service"
head_title = "The visit: start, submission, outcomes, disputes, attempts and cancel"
+++

A **visit** is one Monteur at one job on site. It begins when he says so in
the [field app](@/docs/field-app.md) and ends in one of three ways: the work is done and
its evidence submitted, it could not be done and he says why, or it was begun by
mistake and is taken back.

## Starting

`POST /api/v1/field/jobs/{id}/visit` begins a visit of a job that is placed and
assigned to the Monteur. The service checks „Darf er?“ for the firm and the
person **today**, under the catalogue version the job was created with, and
refuses with `not-eligible` and the
[reasons](@/docs/eligibility.md#the-reasons) otherwise. A job has one open visit
at a time: his own is answered again with `200`, somebody else's with `conflict`.
Before the job's `not_before` day no visit begins, whatever day the job is
assigned for: `wrong-state`, „Dieser Auftrag darf erst ab 01.12.2026 ausgeführt
werden.“

A visit records the Monteur, the person's id in the data directory and the link
it was begun and ended with. A visit its Monteur cannot end does not hold the
job: the firm's office ends it by taking the assignment back or by ending the
person's link, as not begun and without counting an attempt. A person the
firm's entry does not hold has no key.

## A visit that is done

`POST /api/v1/field/visits/{id}/submit` sends what was recorded, by capture:
a scan as it was read, the reading of each register as a decimal string with a
dot, a photo by the digest its upload answered with, a choice by its option.

The service decides again, in this order:

1. The visit is open and his, and the job is still placed.
2. Firm and person may do the work on the day the visit began: a visit
   finished in a cellar and sent after midnight is judged as it was begun.
3. Each photo is one that was [uploaded](@/docs/photo-checks.md) to this visit
   and that capture. Whether it is sharp is what the service measured; a body
   cannot state it. A reason for keeping a photo that is not sharp counts only
   from the third different picture of that capture on.
4. [„Ist es fertig?“](@/docs/completeness.md) under the job's catalogue version.
   A visit that is not complete is refused with `not-complete` and one fault per
   unmet item: `field` is `/captures/<capture>` or
   `/captures/<capture>/values/<register>`, `code` the item's code.
5. The [result document](@/docs/result-document.md) is built and held against
   its published schema.
6. In one transaction: the visit is closed, the job becomes `submitted`, the
   result is stored, `de.fieldlink.job.submitted` is recorded, a kept photo
   leaves a flag for a person, and the assignment is removed.

**When it was finished.** A body may carry `finished_at`, the time the Monteur
said „Fertig“ by the phone, which sends what it finished without a connection
later. It is refused at `/finished_at` before the visit's start (`before-start`;
the start counts at the whole second the service shows it), more than five
minutes ahead of the service's clock (`in-future`), or when it is no time
(`not-a-time`). The service keeps it beside its own `ended_at`, the time it took
the visit; the coordinator's job page and the firm's workspace head the visit with the
finish time and add „Auf dem Telefon fertig: Do, 19.11.2026 09:12. Angekommen: Do, 19.11.2026 11:40.“ when the
two differ by a minute or more. The same applies
to an outcome.

The same body sent again gets the same answer, on a later day too; another body
comes too late and is `wrong-state`. Photos the submission does not name, the
retakes, are deleted.

## A visit that cannot be done

`POST /api/v1/field/visits/{id}/outcome` ends the visit with an **outcome** and,
where the outcome has reasons, one of them. The reason decides who is
**responsible**; the Monteur cannot choose that.

| Outcome | Reason | Responsible | Photo | Ends the job |
|---|---|---|---|---|
| `no-access` Kein Zugang | `room-locked`, `meter-blocked`, `access-refused` | `customer` Kunde | required | on the last attempt |
| `nobody-home` Niemand angetroffen | none | `nobody` niemand | optional | on the last attempt |
| `finding` Befund vor Ort | `cabinet-not-compliant` | `customer` Kunde | required | at once |
| | `installation-damaged`, `unsafe` | `nobody` niemand | required | at once |
| | `wrong-device` | `client` Auftraggeber | required | at once |
| `aborted` Abgebrochen | `material-missing`, `other` | `firm` Firma | optional | on the last attempt |

A note of at most 500 characters is optional and required for `other`. The photo
is one uploaded to this visit under the name `outcome`. Faults name `/outcome`,
`/reason`, `/note` or `/photo`.

`GET /api/v1/field` returns this table with its German labels, so a screen
never carries a copy of it.

## Attempts

A job type states how many failed visits end a job:
[`attempts`](@/docs/catalogue.md), 1 to 9, 1 without the key. The sample allows
two.

- A failed visit with attempts left: the job stays `placed` and assigned, its
  count of failed visits rises, and `de.fieldlink.visit.failed` is recorded with
  `final: false`: an [`appointment@1`](@/docs/api.md#events) `failed` with the
  outcome's label as `reason` and the responsible party.
- The last allowed failed visit, or a `finding` at any time: the job becomes
  `failed`. `visit.failed` is recorded with `final: true` and directly after it
  `de.fieldlink.job.failed`. A result document with `outcome: "failed"` and every
  failed visit is stored, and the Eingang shows the job with „Gescheitert nach …
  Besuchen“.

A failed job is back with the Auftraggeber: it is out of the firm's hands, and
what happens next is a person's decision.

## Disputes

The customer may tell a failed visit differently: „Niemand angetroffen“, yet
somebody was at home. The coordinator or the client's system records that with
`POST /api/v1/visits/{id}/dispute`, with an optional `note` of at most 500
characters, and resolves it with `POST /api/v1/visits/{id}/resolution` and
`{ "responsible": "customer" | "firm" | "client" | "nobody" }`. On the job's page
the Desk shows „Widerspruch erfassen“ on a failed visit, „Strittig“ while it is
open and „Klären“ to resolve it.

- **Opening** records `de.fieldlink.visit.failed` again for that visit, with
  `disputed: true`. A dispute already open is answered as it is (`200`).
- **While open** the visit owes nothing: no
  [Fehlfahrt](@/docs/statements.md#what-is-owed) is put on a statement.
- **Resolving** records `visit.failed` once more with the resolved `responsible`
  and without `disputed`. The resolved party decides what is owed, whatever the
  outcome's reason said.
- A visit that is already on a statement is refused with `wrong-state` and the
  fault `on-statement`: the firm objects to the statement's line instead. A
  resolution without an open dispute is `wrong-state`.
- The note is the customer's word. No event carries it, the firm never sees it,
  an [erasure](@/docs/api.md#erasure) removes it, and a note on an erased job is
  refused.

The job's history records „Widerspruch zum erfolglosen Besuch erfasst“ and
„Widerspruch geklärt“, each with who did it.

## Taking a visit back

`POST /api/v1/field/visits/{id}/abandon` („Doch nicht begonnen“) closes a visit
that was begun by mistake. It counts nothing: the job is as it was, the visit's
photos are deleted, and the job's history notes it.

## Cancel

`POST /api/v1/jobs/{id}/cancel` and a start lock the job, so exactly one of them
wins.

- While a visit is open the cancel is refused with `already-started` and
  `started_at`: somebody is at the meter. It goes through once the visit has
  ended or was taken back.
- A job that is `submitted` or `failed` cannot be cancelled: `wrong-state`.
- A cancelled job loses its assignment and leaves the field app.

## What the Auftraggeber sees

`GET /api/v1/jobs/{id}` shows the job's visits: attempt, times, firm, the end,
and for a submitted visit every capture with its value and each photo with its
measure. Who did the visit is named once it is closed, with „Darf er?“ for firm
and person on that day. An open visit shows no person.

{{ <screenshot
  name="job-visit"
  alt="A job's page on the coordinator's screen at its visit: visit 1 on 19.11.2026 by Elektro Meier GmbH, carried out by Jonas Keller, submitted. A table of evidence lists each step with its value: the old meter's number as scanned, its reading, its photo with the sharpness measure, the new meter's number as typed, its reading and its photo."
  caption="The job's page at its visit: who did it, and every capture with its value and photo." /> }}

`flags` are what a person should look at: a photo kept with a reason, a failed
job. `POST /api/v1/jobs/{id}/flags/{flag_id}/seen` acknowledges one, once; it
then leaves the Eingang.
