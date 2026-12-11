+++
title = "Acceptance"
description = "The completion notice of a submission, acceptance by silence at its date, acceptance by a person or a system, the objection that names a defect and returns the job for rework, and the marks that ask a person to look."
weight = 64

[extra]
group = "The service"
+++

A submitted job is evidence, not yet money. The submission is the firm's
**completion notice** (<span lang="de">Fertigstellungsanzeige</span>): the firm
asks for acceptance by a date. The framework agreement between the Auftraggeber
and the firm must say that a submission in fieldlink is that notice and reaches
the Auftraggeber at once; fieldlink cannot say it for them.

## The notice and its date

At the submission the service stores the notice in the same step: the firm, the
instant, the **acceptance date** and one sentence:

> Elektro Meier GmbH meldet den Auftrag PM-4712 als fertiggestellt und bittet um
> Abnahme bis zum 03.12.2026. Wird die Abnahme bis dahin nicht unter Angabe
> mindestens eines Mangels verweigert, gilt die Leistung als abgenommen
> (§ 640 Abs. 2 BGB).

The date is the submission's day in Europe/Berlin plus the framework's
`acceptance_working_days`, Monday to Friday without the public holidays of the
Auftraggeber's Bundesland. It is computed once and every answer shows the stored
date. A submission on Thursday 19.11.2026 with 10 working days in Nordrhein-Westfalen
is accepted by silence with the date 03.12.2026; one on Friday 18.12.2026 at 23:59
with 05.01.2027 (Christmas and New Year's Day are not counted). Fifteen working
days, the most a framework may state, never reach 30 calendar days, beyond which
an acceptance period needs an express agreement (`DE-BGB-271a-3`).

## Silence accepts

A pass runs every half minute. A submitted job whose acceptance date has ended in
Berlin without an objection to its notice is accepted **with that date**, however
late the pass runs: a service that was down over the date accepts with the date,
not with the day it came back. How: `lapsed` (<span lang="de">„Frist
abgelaufen"</span>). Nobody has to act.

## A person or a system accepts

`POST /api/v1/jobs/{id}/acceptance` with `{ "decision": "accept", "defects": [],
"note": null }` accepts at once, as `person` for the coordinator and as `system`
for a client system's token. Defects named here are **reserved**
(<span lang="de">unter Vorbehalt</span>): the job is accepted and earns as any
other. `POST /api/v1/acceptances` accepts up to 500 jobs at once, all or nothing.
No request names a date or an instant: the service decides both, and a field for
one is refused as unknown.

{{ <screenshot
  name="abnahme"
  alt="Abnahme on the coordinator's screen: one job waits, none of them marked. The row shows reference PM-4711, Hauptstraße 12, Elektro Meier GmbH, submitted on 19.11.2026, to be accepted by 03.12.2026 with 11 working days left, and the actions Ansehen, Abnehmen and Mangel melden."
  caption="<span lang=\"de\">Abnahme</span>: what waits, the marked jobs first, each with its date and the working days left." /> }}

## An objection

`{ "decision": "object", "defects": ["serial-mismatch"], "note": "…" }` before the
date has ended refuses acceptance (`DE-BGB-640-2`). It names at least one defect of
the closed list; `other` needs a note of at most 500 characters:

| Code | Label |
|---|---|
| `serial-mismatch` | Zählernummer stimmt nicht |
| `reading-implausible` | Zählerstand nicht plausibel |
| `photo-unusable` | Foto nicht verwertbar |
| `seals-damaged` | Eichmarken oder Plomben beschädigt |
| `installation-faulty` | Einbau fehlerhaft |
| `other` | Anderer Mangel |

An objection after the date ended, or to an accepted job, is refused with
`wrong-state` and the member `accepted_on`. Of an acceptance and an objection sent
at the same moment exactly one takes effect; the other names what happened.

## Rework

An objection returns the job to its firm: `placed` again, unassigned, its failed
visits counted afresh. The firm's workspace and the field app show
<span lang="de">„Nacharbeit"</span> with the defects and the note, and the firm's
offer address gets an e-mail that says only that a job needs rework. A rework
visit is a whole visit again: its submission stores a new result beside the first
and issues a new notice with a new date. Rework is the firm's
<span lang="de">Nacherfüllung</span> and earns nothing; neither does a failed
rework visit. A rework round whose visits fail as often as the job type allows
fails the job. There is no limit to returns; from the second, Eingang shows a row.

## Marks and the sample

A submitted job is **marked** for a person when a photo was kept with a reason, or
when the framework's **sample** picks it. The sample takes `sample_percent` of the
submitted jobs: HMAC-SHA256 of the job's id under the deployment's
`acceptance.sample_key`; its first four bytes as a number, modulo 10,000, below the
percentage times 100. The same job and key always give the same answer, and a firm
cannot compute it without the key. A mark never holds a job: silence still accepts
it at its date. No firm route, firm screen or event shows a mark.

## Events

`de.fieldlink.job.submitted` carries `accept_by` and `returns` in its
`de.fieldlink` extension;
`de.fieldlink.job.accepted` the date, how and the reserved defects;
`de.fieldlink.job.returned` the defects and the count of returns, never the note.
