+++
title = "The firm's workspace and the field app"
description = "How a firm that took a package gets its workspace link, gives its Monteure their links and assigns jobs by street and day, and what the field app, the Monteur's page on a phone, needs and does not do."
weight = 58

[extra]
group = "The service"
head_title = "The firm's workspace and the field app: links, assignments and the Monteur's phone"
+++

A firm that took a [package](@/docs/packages.md) does the rest without an account:
its office opens a **workspace** from a link, and each Monteur opens the **field
app** (<span lang="de">Einsatz</span> on screen) on a phone from a link the office
made. A link is a key. Whoever holds it sees
what it opens, so each ends by itself and can be ended by hand.

## The two links

| Link | Opens | Made | Ends |
|---|---|---|---|
| `{public_url}/f#flf_…` | The workspace of one firm: its jobs with addresses and names, its people, who does what. | When the firm takes a package and has no live link; again when the coordinator sends a new one from the package's page. It travels by e-mail to the framework's address. | After 90 days; when the firm has nothing left to see: no placed or submitted job, no unpaid money (an accepted job, or a statement without its paid date), and 14 days have passed since its last job ended and its last statement was paid; when a new one is sent; when its e-mail could not be sent. |
| `{public_url}/einsatz#flm_…` | The field app for one person of the firm: the jobs assigned to that person. | By the office, on „Monteure“. It is shown once, to copy or share. | After 30 days; when the office makes a new one or ends it („Sperren“); when the firm gets a new workspace link; when the person leaves the firm's entry in the data directory. |

The key is the part after `#`. A browser does not send that part to a server, so
it reaches no access log and no referrer. The page takes it, removes it from the
address and sends it as `Authorization: Bearer …` like any
[token](@/docs/api.md#credentials-and-roles). The service stores the SHA-256
digest of a key and never the key: a link that is lost is replaced, not looked
up.

A key that is wrong, ended or expired gets the same `401` as no key at all. A
valid key on a route of another kind gets `403`. An id outside a link's reach,
such as another firm's job, answers `404` exactly as an id that does not exist.

If the e-mail with the workspace link cannot be sent, the link is ended, the
message's text is erased and the coordinator's Eingang shows „Link an … nicht
zugestellt“ with „Erneut senden“.

## The workspace

**Aufträge** lists the firm's jobs by street: how many are open, assigned, done
and failed, and the earliest due day. A street shows its jobs by house number
with their state:

{{ <screenshot
  name="firm-workspace"
  alt="The firm's workspace of Elektro Meier GmbH for Stadtwerke Musterstadt, page Eure Aufträge: 31 open, 4 assigned, 1 done, 0 failed. A table lists the streets with postcode, the counts per state and the earliest due day; each street with open jobs has the button Straße zuteilen."
  caption="The workspace: the firm's jobs by street. <span lang=\"de\">„Straße zuteilen“</span> gives a street's open jobs to one person for one day." /> }}

| State | Label | Meaning |
|---|---|---|
| `open` | offen | Placed with the firm, assigned to nobody. |
| `assigned` | zugeteilt | A person and a day are set. |
| `started` | begonnen | That person's [visit](@/docs/visit.md) is open. |
| `done` | erledigt | Submitted, accepted or settled. |
| `failed` | gescheitert | [Failed](@/docs/visit.md#attempts). |

A failed visit the customer [disputes](@/docs/visit.md#disputes) shows „Strittig –
wird geklärt“ until the Auftraggeber resolves it; the firm never reads the
customer's note.

A job that ended more than 14 days ago is not listed; its statements stay
reachable under Abrechnung while the link lives.

**Monteure** lists the people of the firm's entry in the
[data directory](@/docs/frameworks.md) with „Darf er?“ for today, for each job
type among the firm's placed jobs, and the state of each person's link. People
are entered by the Auftraggeber, with their Nachweise; the office cannot add one.

**Zuteilen** gives jobs to one person for one day: selected jobs, at most 500, or
a whole street. It is all or nothing, and it is refused

- when the person may not do one of the job types on that day, with the
  [reasons](@/docs/eligibility.md#the-reasons) and the earliest day that cures
  them;
- for a day in the past, or before a job's `not_before`;
- for a job whose visit has begun, or that is not placed any more;
- for a job agreed with the customer for another day, unless the office states a
  new agreement: „Mit dem Kunden ist der 01.12.2026 vereinbart. …“
  (`agreed-elsewhere`).

{{ <screenshot
  name="firm-assign"
  alt="The firm's workspace with the sheet Aufträge zuteilen open: Wer? Jonas Keller, darf; Wann? a day; the box Mit dem Kunden vereinbart ticked, Wann am Tag? with Ganzer Tag, Vormittag, Nachmittag and Uhrzeit, Uhrzeit chosen, von 08:00, bis 10:00, and the note that the Auftraggeber learns the appointment as exactly as the firm states it while who goes stays with the firm."
  caption="<span lang=\"de\">„Mit dem Kunden vereinbart“</span>: the day, and a half day or a window, go to the Auftraggeber as a confirmed appointment; who goes stays with the firm." /> }}

**Mit dem Kunden vereinbart.** When the office has agreed the day with the
household, it ticks this box in the same dialog and says how exactly: „Ganzer
Tag“, „Vormittag“, „Nachmittag“ or „Uhrzeit“ with „von“ and „bis“ (`HH:MM`). The
request's `agreed` is `{}` for the whole day, `{ "half_day": "morning" }` or
`"afternoon"`, or `{ "from": "08:00", "until": "10:00" }`; a half day and a window
exclude each other. The day goes to the Auftraggeber as
`de.fieldlink.visit.scheduled`, an [`appointment@1`](@/docs/api.md#events)
`confirmed` with `half_day` or `from` and `until`; who goes stays with the firm.
The job then shows „vereinbart: Di, 01.12.2026, 08:00–10:00“ in the workspace and
on the coordinator's job page. The agreement stays when the assignment is taken
back; the same agreement again sends nothing; another day needs a new agreement.

**Zuteilung aufheben** takes jobs back. The office can always free a job: if a
visit was begun for it, that visit is ended as not begun and counts as no
attempt, and the answer's `abandoned` says how many were. Ending a person's link
does the same for every visit that person had begun, so a lost phone holds no
job. A new link for the firm ends the links of all its people.

Who does what is the firm's own matter, and so is the day unless the office
states it as agreed with the customer. No answer to the Auftraggeber, no event
and no history entry names the person; the Auftraggeber sees who did a visit
once that visit is closed.

## The field app

The field app is a web page for a phone held in one hand. It shows the Monteur's day by
building, opens a job by scanning the old meter's code or typing its number, and
leads through the captures of the job type one screen at a time. „Fertig“ appears
when the [completeness rule](@/docs/completeness.md) of the job's catalogue
version is met; until then the page names what is missing. The service decides
again when the visit is [submitted](@/docs/visit.md#a-visit-that-is-done).

{{ <screenshot
  name="einsatz-capture"
  width={640}
  alt="The field app on a phone, the step Foto des alten Zählers, 3 of 7 for reading the old meter. The camera shows a meter's plate with its register and a code. Under the picture a line says Scharf with the measure beside it, and a bar is filled far past a mark that stands for the threshold of 100. One button at the bottom: Foto aufnehmen."
  caption="One capture per screen. Before the shutter, the bar shows the picture's sharpness against the job type's threshold: <span lang=\"de\">„Scharf.“</span>" /> }}

{{ <screenshot
  name="einsatz-done"
  width={640}
  alt="The field app on a phone after a finished visit: the heading Erledigt, then what goes to Stadtwerke Musterstadt line by line: the old meter's number and reading, the new meter's number and reading, the seals unversehrt, and two photos. One button at the bottom: Nächster Zähler."
  caption="<span lang=\"de\">„Erledigt.“</span> The page lists what now goes to the Auftraggeber, and leads to the next meter of the building." /> }}

What the field app needs of a phone:

- A current browser with WebAssembly. Nothing is installed.
- A connection. A request that fails shows „Keine Verbindung. Deine Eingaben
  bleiben hier.“ and keeps what was entered for this visit in the page's session.
- A camera, for the live [sharpness bar](@/docs/photo-checks.md). Without camera
  access a photo can be taken with the phone's camera app and chosen as a file.
- Reading codes with the camera works where the browser offers it. The number can
  always be typed.

What it does not do:

- **Work offline.** A visit is started, its photos are uploaded and it is
  submitted online.
- **Sign in.** The link is the credential. There is no account, no password and
  no second factor.
- **Take a signature.** A job type with a capture of kind `signature` shows that
  the field app cannot record one; such a visit ends with an outcome.
- **Know where the phone is.** It asks for no position and the service's pages
  forbid it by `Permissions-Policy`.
- **Plan a route or an appointment.** The day is a list by street and house
  number; a building's heading opens the phone's map app.

## The routes

The workspace and the field app use the routes under `/api/v1/firm` and
`/api/v1/field` of the [interface](@/docs/api.md). Every one of them takes the
firm or the Monteur from the credential, never from the address or the body.

In [development mode](@/docs/running.md#development-mode)
`GET /api/v1/dev/session?role=firm` and `?role=monteur` hand out a link key of
their own, beside any the office made, and the photo and scan screens offer
sample pictures and a sample scan.
