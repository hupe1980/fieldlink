+++
title = "Work requests from an asset register"
description = "An asset register orders meter exchanges and inspections as work-request@1 (TMF697 Work Order): one request per visit, one job per device, and a signed event for every change until the new device's plate, readings and seals are back."
weight = 57

[extra]
group = "The service"
head_title = "Work requests (TMF697): meter exchanges ordered by an asset register"
+++

An asset register knows which meter reaches the end of its
<span lang="de">Eichfrist</span>, its verification period. It asks for the visit;
fieldlink hands it to a contracted firm and tells the register what became of every
device. Both documents are the Open Utility Stack's role contract
[`work-request@1`](https://hupe1980.github.io/open-utility-stack/contracts/profiles/work-request@1.schema.json),
built on TMF697 Work Order, so any register that writes it can ask.

## Asking

`POST /api/v1/workOrder` takes one request for one visit: a site, a last day and up
to 20 lines, one per device. The `system` or the `coordinator`
[role](@/docs/api.md#credentials-and-roles) may send it, at most 64 KiB.

```json
{
  "profile": "work-request@1",
  "client_reference": "register:plan/P-7/0042",
  "site": { "id": "site-4711", "metering_point": "DE0001234567890000000000000012345" },
  "cause": { "code": "eichfrist", "plan": "P-7", "lot": "L-2019-EMH-03" },
  "due_date": "2027-12-31",
  "lines": [
    { "id": "1", "kind": "exchange", "medium": "electricity",
      "device": { "number": "Z-100233", "serial": "12345678", "identification": "1EMH0012345678" },
      "install": { "model": "eBZD" } }
  ]
}
```

Every line becomes a job with the reference `<client_reference>#<line id>`. The scan
on site is compared with the device's `identification`, or with its `serial` where it
has none; `install` is shown to the firm and the Monteur.

## Answers

| Status | Meaning |
|---|---|
| `201` | The work order, with a job for every line. |
| `200` | The same request came before: the work order as it is now, under the same id. |
| `400` `reference-mismatch` | The `Idempotency-Key` header names another reference. Nothing was stored. |
| `422` `invalid-input` | A line cannot become a job, so none did. `faults` names each field of the request. |
| `422` `idempotency-mismatch` | The reference names another request. |
| `503` `unavailable` | The deployment has no `work-requests.toml`. |

`400` and `422` are final; `503` is worth a retry. The `client_reference` is the
request's idempotency key, as the stack's convention REF-4 says: a repetition gets the
work order as it is now, at any time, with or without an
[`Idempotency-Key`](@/docs/api.md#idempotency-key), which may only repeat the
reference. Content is compared, not bytes, so another key order or spacing is the same
request; a sender should still resend its first bytes. A request
whose `market_precondition` is `pending` is refused: send it once the market has
answered. `priority` and `extensions` are not read; the due day decides.

## Packages by plan

Requests with the same `cause.plan` and a due day in the same month join one proposed
[package](@/docs/packages.md) per firm and job type until it is called off. A year's
plan sent visit by visit is twelve packages, not thousands.

## Hearing what became of it

Each change of a line's state records the event `de.fieldlink.work-order.changed`
with `subject` = `client_reference`. [Subscribe](@/docs/webhooks.md) the register to
it; `GET /api/v1/workOrder/{id}` returns the newest document. Its `data` is the whole
work order, so a receiver that missed one event loses nothing.

| State of a line | Its job |
|---|---|
| `acknowledged` | is waiting for a firm. |
| `inProgress` | was taken by a firm, or waits for [acceptance](@/docs/acceptance.md). |
| `completed` | is accepted. A returned submission is never reported as done. |
| `failed` | ended without the work; `reason.code` is `access.denied`, `device.mismatch` or `other`. |
| `cancelled` | was [cancelled](@/docs/job-document.md#the-states-of-a-job). |

The work order is `partial` when it ended with some lines completed and others not. A
completed exchange carries what the register books:

```json
{
  "id": "1",
  "state": "completed",
  "done_on": "2026-11-19",
  "removed": {
    "number": "Z-100233", "serial": "12345678", "identification": "1EMH0012345678",
    "readings": [{ "obis": "1-0:1.8.0", "value": "18342.7", "unit": "kWh", "at": "2026-11-19T07:00:00Z" }],
    "seals_intact": false
  },
  "installed": {
    "serial": "60777001", "identification": "1ESY1160777001", "manufacturer": "ESY",
    "approval": "DE-16-MI003-PTB012", "marking_year": 2026,
    "readings": [{ "obis": "1-0:1.8.0", "value": "0", "unit": "kWh", "at": "2026-11-19T07:00:00Z" }]
  },
  "metrology_concern": { "code": "seal-broken" },
  "evidence": [{ "kind": "plate-photo", "digest": "sha256:…", "ref": "https://…/api/v1/jobs/…/photos/sha256:…" }]
}
```

A photo is fetched from its `ref` with the register's own credential.
`extensions["de.fieldlink"]` names the job and the
[result document](@/docs/result-document.md) of each line. The document holds no
address, no name and nothing a person wrote. An
[erasure](@/docs/api.md#erasure) removes the readings and the evidence of the
household's lines, also from the events already stored; the devices stay.

## Setting it up

Two files of the [data directory](@/docs/frameworks.md), checked at the start:

**`work-requests.toml`** says which job type does a kind of work on a medium. A
request for a pair it does not name is refused at that line.

```toml
[[line]]
kind     = "exchange"                                  # exchange | inspect
medium   = "electricity"                               # electricity | gas | water | heat
job_type = "turnuswechsel"                             # a job type with the profile device-work.v1
intact   = "intact"                                    # the option that says the seals are whole
concerns = { "marks.damaged" = "seal-broken" }         # seal-broken | intervention-visible | other
```

The job type has the [profile](@/docs/catalogue.md#jobs-id-toml) `device-work.v1`
and compares a scan with the device's serial. An `exchange` results in
`device-change.v1`, an `inspect` in `work-report.v1`. The registers of a gas, heat or
electricity meter may be short (`1.8.0`); a water meter's are written in full
(`8-0:1.0.0`).

**`sites.csv`** gives the address of a site whose register keeps none, separated by
semicolons. It is read with each request, so a new site needs no restart. A generator
checks its file offline with [`fieldlinkd check --sites`](@/docs/running.md#checking-the-files).

```csv
site;street;house_number;addition;postcode;town
site-4711;Lindenstraße;12;;48143;Musterstadt
```

## Try it

Against `just dev`, with the
[sample request](https://github.com/hupe1980/fieldlink/blob/main/examples/field-work/work-request.json):

```sh
TOKEN=$(curl -s "http://127.0.0.1:8080/api/v1/dev/session?role=coordinator" | jq -r .token)
curl -s -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  --data @examples/field-work/work-request.json http://127.0.0.1:8080/api/v1/workOrder
```

The two jobs are on the Desk under <span lang="de">Aufträge</span>, and their package
under <span lang="de">Pakete</span>.
