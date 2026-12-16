+++
title = "Appointments"
description = "How each job type reaches its appointment: none, agreed with the household, announced in writing two weeks ahead with an Ersatztermin, or booked by the Auftraggeber itself under a revision of its own."
weight = 62

[extra]
group = "The service"
head_title = "Appointments: none, agreed, announced, or the client's own"
+++

Not every job needs an appointment, and the law treats those that do differently.
Each job type says which it is in its [`[appointment]`](@/docs/catalogue.md) table.
The policy is part of the catalogue version, so a job keeps the one it was created
under.

| Policy | For | What the firm can state when it assigns |
|---|---|---|
| `none` | Deadline-only work, such as a site inspection without access to a home. | A day for its Monteur. No appointment, no [household link](@/docs/household.md), no `confirmed` event. |
| `agreed` | Work the firm agrees with the household. | A day agreed, as a whole day, a half day or a window. With `window = true`, only a window. |
| `notice` | Meter work under the Messstellenbetriebsgesetz. | An agreed day as above, or a day **announced in writing**: at least `lead_days` ahead (14 by default, `DE-MsbG-38`) and with an Ersatztermin. |
| `client` | Work whose appointment the Auftraggeber books with its own customer, such as a telecom repair. | Only who goes on the day the Auftraggeber [stated](#the-client-s-appointment). It cannot agree, announce or move that day (`client-owned`). With `window = true` the Auftraggeber states a clock window: a telecom provider documents every agreed appointment to the consumer (`DE-TKG-58-2`), and a window is what it documents. |

The [sources](@/docs/sources.md) quote both rules. A day the household itself asked
for on its page needs no notice: the firm agrees it.

## An announcement

The firm's office announces a street or a selection of jobs in the assign sheet:
„Schriftlich angekündigt", the day and its slot, the Ersatztermin's day and slot,
and its places. The sheet shows the first day an announcement made today may name
before anything is sent.

```json
{"person":"jonas-keller","day":"2026-12-03","street":{"postcode":"48143","street":"Werkstraße"},"jobs":null,"announced":{"half_day":"morning","alternative":{"day":"2026-12-07","from":"08:00","until":"10:00","places":2}}}
```

| Refusal | Field | When |
|---|---|---|
| `too-early` | `/day`, `/announced/alternative/day` | The day or the Ersatztermin lies before today plus `lead_days`; the sentence names the first permitted day. |
| `same-day` | `/announced/alternative/day` | The Ersatztermin is the announced day. |
| `range` | `/announced/alternative/places` | Fewer than one place, or more places than jobs announced. |
| `no-notice` | `/jobs/{i}` | The job type is not `notice`. |
| `no-appointment` | `/jobs/{i}` | The job type is `none`; nothing may be agreed or announced. |
| `window-required` | `/jobs/{i}` | The job type needs a window and the slot is a day or a half day. |
| `one-of` | `/announced` | Both `agreed` and `announced`. |

„Darf er?" is decided for the announced day and for the Ersatztermin. fieldlink
writes no letter: the Auftraggeber or the firm sends it, and the [household
page](@/docs/household.md)'s link with it.

## The Ersatztermin

The household takes the Ersatztermin with one button on its page, until the day
before the announced day. Its job alone moves: the agreed day becomes the
Ersatztermin, the Monteur's plan follows, an open wish is closed, and the job's
history says the household chose it.

The places are first come, first served. However many households press at the same
moment, exactly as many get it as there are places; the others are told it is gone,
keep the announced day, and can wish for another below. A repetition by the
household that took it changes nothing. A cancelled or erased job gives its place
back.

| Answer | When |
|---|---|
| `200` | Taken, or taken before by this household. The page as it is now. |
| `409` `conflict` | Every place is taken. |
| `409` `wrong-state` | No Ersatztermin, the time to take it is over, the job is no longer open, or the visit has begun. |
| `403` `forbidden` | The request did not come from the page itself. |

The firm sees on the job how many places are taken. The household never sees how
many there are.

## The client's appointment

Under `client` the Auftraggeber's own system, or its office on the Desk with
„Termin bestätigen", states the appointment with a revision number of its own:

```http
PUT /api/v1/jobs/{id}/appointment
{"revision":2,"day":"2026-12-03","from":"08:00","until":"10:00"}
```

`half_day` (`morning` or `afternoon`) takes the place of `from` and `until`; neither
means the whole day. A coordinator or a system credential may state it; a firm, a
household or a Monteur may not. The revision decides what happens:

| Revision | Answer | Effect |
|---|---|---|
| Higher than the stored one, or the first | `200`, the job | The appointment is replaced, an assigned Monteur's plan moves to the new day, the household's open wish is closed, the history names the writer, and one `confirmed` event is published. |
| The stored one, the same body | `200`, the job | Nothing. However often a statement is repeated, it is stored and published once. |
| Lower, or the stored one with another body | `409` `conflict` | Nothing; the sentence names the current revision. |

| Refusal | Field | When |
|---|---|---|
| `invalid-date` | `/day` | Not a date. |
| `past` | `/day` | The day lies before today. |
| `window-required` | `/from` | The job type needs a window and none was given. |
| `range` | `/revision` | The revision is below 1. |
| `not-client-owned` | | The job type's policy is not `client`. |
| `409` `wrong-state` | | The job is done, cancelled or failed, or its visit has begun. |

The household's page shows the stated window and who agreed it. A wish for
another day goes to the Auftraggeber: the Desk shows it on the job next to
„Termin bestätigen", prefilled with the wished day, and the current day stands
until a new revision is stated.

## Events

An agreement, an announcement and a taken Ersatztermin are each an
[`appointment@1`](@/docs/api.md#events) `confirmed` about the job. fieldlink's
extension says on what the day rests:

```json
{"job_id":"01a27b7b-8850-70f2-9b3e-eb90cc8f6167","firm":"elektro-meier","basis":"notice","alternative":{"date":"2026-12-07","from":"08:00","until":"10:00"}}
```

`basis` is `agreed`, `notice` or `client`; `alternative` comes only with `notice`,
`revision` only with `client`. `firm` is null while a client's appointment is
stated before a firm took the job. After a
household took the Ersatztermin, the new day is `agreed`, caused by the household:
`authtype` `unauthenticated`, no `authid`. No event says how many places an
Ersatztermin has or who took one.
