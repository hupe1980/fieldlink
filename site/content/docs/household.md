+++
title = "The household's appointment page"
description = "A link the Auftraggeber sends a household: the agreed day at the precision agreed, a calendar entry, the contact, and a wish for other days that the firm answers."
weight = 63

[extra]
group = "The service"
head_title = "The household's appointment page: the day, the calendar and a wish"
+++

A household learns its appointment from the Auftraggeber's own letter or message.
That letter can carry a link to a page (<span lang="de">Terminseite</span> on screen)
that stays current: the day the firm agreed, a button that puts it into the
calendar, whom to call, and a form to wish for other days. The page shows no name,
no address and no meter: whoever holds the link learns that work is planned, and
when.

{{ <screenshot
  name="termin"
  width={640}
  alt="The household's appointment page on a phone, sent by Stadtwerke Musterstadt: the appointment for a Zählerwechsel Strom with its date and the window 8 to 10 o'clock, that someone from Elektro Meier GmbH comes, a request to be at home, and the button In den Kalender."
  caption="The agreed window as the household sees it, with <span lang=\"de\">„In den Kalender“</span>." /> }}

## The link

| Request | Who | What it does |
|---|---|---|
| `POST /api/v1/jobs/{id}/household-link` | coordinator, client system | Makes a link and answers `201` with its `url`, `<public_url>/t/<key>`, once. A newer link ends the older one. |
| `GET /api/v1/household/{key}` | the link | The page's content. It changes nothing. |
| `POST /api/v1/household/{key}/day-request` | the link, from its page | A wish for other days. |
| `POST /api/v1/household/{key}/alternative` | the link, from its page | [Takes the Ersatztermin](@/docs/appointments.md#the-ersatztermin) of a written announcement. |

The key is 256 random bits; the database keeps only its SHA-256 digest, so the
Desk shows the address once, with a copy button. A job that is cancelled, done,
failed or [erased](@/docs/api.md#erasure) gets no new link (`wrong-state`).

A link leads nowhere, with one `404` whatever the reason, after a newer link,
14 days after its job ended, and after an erasure. Until then a cancelled or
finished job says so in one sentence.

## What the page shows

```json
{"anrede":"sie","auftraggeber":{"name":"Stadtwerke Musterstadt","phone":"0800 1234 560","email":"messwesen@stadtwerke-musterstadt.example"},"job_type_name":"Zählerwechsel","firm_name":"Elektro Meier GmbH","state":"open","agreed":{"on":"2026-12-15","from":null,"until":null,"half_day":"morning","basis":"notice","alternative":{"on":"2026-12-17","from":"08:00","until":"10:00","half_day":null}},"period":{"first":"2026-12-01","last":"2027-01-31"},"request":null,"choosable":["2026-12-08","2026-12-09"],"requestable":true,"alternative":{"on":"2026-12-17","from":"08:00","until":"10:00","half_day":null,"take_until":"2026-12-14","state":"free"}}
```

(The answer, with the list of choosable days shortened to two.)

- **The day at its precision.** A window reads „8 bis 10 Uhr", a half day
  „vormittags", a day alone the date and that the firm agrees the time. Before a
  day is agreed, the page names the planned period.
- **„In den Kalender"** writes an iCalendar file (RFC 5545) in the browser: a
  window is a timed entry in `Europe/Berlin`, a day or half day an all-day entry
  that does not block the calendar. A half day never becomes invented hours. The
  entry's id is a digest of the key, so a second download updates the entry and
  the file never contains the link.
- **The Ersatztermin** of a day [announced in writing](@/docs/appointments.md):
  its day and slot, until when it can be taken, and one button. Taken, gone or
  past, the page says so. It never says how many places there are.
- **The contact** is the Auftraggeber's `phone` and `sender_email` from
  [`auftraggeber.toml`](@/docs/frameworks.md).
- **The address form** follows the Auftraggeber's `anrede`: „Sie" or „du",
  each written out in German, and an English version a button away.

## A wish for another day

```json
{"days":["2026-12-15","2026-12-16"],"half_day":"afternoon"}
```

The household names one to three working days after today and within the
period, and optionally a half day. A wish **changes no appointment**: the firm's
workspace counts the wishes of each street in its overview and marks the job
„Haushalt wünscht anderen Tag", the Desk shows the wish on the job, and the firm
calls and agrees a day. Agreeing any day closes the wish. Where the Auftraggeber
books the appointment itself (`client_owned` in the page's answer), the page says
so, the wish goes to the Auftraggeber's Desk instead, and the
[next revision](@/docs/appointments.md#the-client-s-appointment) closes it.
A newer wish replaces the open one; each is in the job's history as made by the
household.

| Refusal | When |
|---|---|
| `invalid-input` | No day, more than three, a day twice (`/days`), a day not on offer (`/days/0`), an unknown half day (`/half_day`). |
| `wrong-state` | The job is no longer open, or the Monteur's visit has begun. |
| `rate-limited` | Five wishes today for this job already; tomorrow takes them again. |
| `forbidden` | The request did not come from the page itself: it needs `Sec-Fetch-Site: same-origin` or an `Origin` equal to `public_url`. |

No [event](@/docs/api.md#events) carries a wish: it holds a household's days, and
the client system learns the day that counts from the agreed appointment.
