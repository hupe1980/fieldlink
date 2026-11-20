+++
title = "The result document"
description = "The document a client's system books from when a job is submitted or has failed: its fields, its digest, its JSON Schema, where it is read and what it does not contain yet."
weight = 62

[extra]
group = "The service"
head_title = "The result document device-change.v1: fields, digest and schema"
+++

When a job is submitted or has failed, the service stores one **result
document**. It is what the client's system books from. It is stored once, never
changed, and read byte for byte.

```sh
curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8080/api/v1/jobs/$JOB/result | jq .
```

The answer is `application/json`; its `ETag` is the digest of the bytes, SHA-256
as `sha256:` and 64 hex digits. Before there is a result the route answers
`404 not-found` with „Für diesen Auftrag gibt es noch kein Ergebnis.“ The
[command line](@/docs/cli.md#job-result) prints the same bytes.

The events `de.fieldlink.job.submitted` and `de.fieldlink.job.failed` name the
result by `shape`, `href` and `digest` and do not carry it: a result holds
serials and readings, and [no event does](@/docs/api.md#events). A system that
receives the event reads the document with its own credential and can compare
the digest.

## device-change.v1

A job type names the shape of its result with
[`result`](@/docs/catalogue.md). The service knows one shape,
`device-change.v1`: a device was exchanged. Its JSON Schema (draft 2020-12) is
published at
[`/schemas/results/device-change.v1.json`](../../schemas/results/device-change.v1.json)
and kept in the repository under `schemas/results/`. A result that does not fit
its schema is not stored: that is a fault of the service, answered as
`internal`.

```json
{
  "shape": "device-change.v1",
  "outcome": "done",
  "job": {
    "id": "01a1f71f-49cd-7412-8837-8636ba89f713",
    "reference": "PM-4714",
    "assets": [],
    "type": "zaehlerwechsel",
    "catalog_version": "sha256:9b70e7943c9c6e217cd12458c45a4b1e88452f83cb42b03bc17079b773aefafc"
  },
  "visit": {
    "id": "01a1f720-a7ea-71e2-9b13-8f9ee207beeb",
    "attempt": 1,
    "started_at": "2026-11-19T07:01:29Z",
    "ended_at": "2026-11-19T07:01:30Z",
    "firm": {
      "id": "elektro-meier",
      "name": "Elektro Meier GmbH"
    },
    "person": {
      "id": "jonas-keller"
    }
  },
  "old_device": {
    "serial": "1ESY1160147213",
    "scan": {
      "raw": "1ESY1160147213",
      "entered": "typed"
    },
    "readings": [
      {
        "register": "1.8.0",
        "unit": "kWh",
        "value": "45210.5"
      }
    ],
    "photo": {
      "capture": "old-photo",
      "digest": "sha256:4438aff8ecab97e45a89b08f4c2311c9670fec426226ec3bf1671148964d814b",
      "sharpness": 5959,
      "threshold": 100,
      "sharp": true,
      "kept": null
    }
  },
  "new_device": {
    "serial": "1ESY1160777002",
    "scan": {
      "raw": "{V1\r\nAA1ESY1160777002\r\n}",
      "entered": "scanned"
    },
    "readings": [
      {
        "register": "1.8.0",
        "unit": "kWh",
        "value": "0"
      }
    ],
    "photo": {
      "capture": "new-photo",
      "digest": "sha256:e43039de6a35176a32493a82c3cb4d14be3ff0fea746d3580112b417f7c05896",
      "sharpness": 6,
      "threshold": 100,
      "sharp": false,
      "kept": {
        "code": "too-dark",
        "label": "Zu dunkel im Raum",
        "note": null
      }
    }
  },
  "seals": {
    "option": "intact",
    "label": "unversehrt"
  },
  "marks": [
    {
      "code": "photo-kept",
      "label": "Foto mit Begründung behalten",
      "capture": "new-photo"
    }
  ],
  "failed_visits": []
}
```

| Field | Rule |
|---|---|
| `outcome` | `done` or `failed`. |
| `job.reference`, `job.assets` | As the [job document](@/docs/job-document.md) gave them. |
| `job.catalog_version` | The version the visit was decided under. |
| `visit` | The submitted visit; `null` when the job failed. `started_at` and `ended_at` are the service's clock at the start and at the accepted submission, never rounded. |
| `visit.person.id` | The id of the person in the data directory. No name. |
| `old_device`, `new_device` | Both present when `done`, both `null` when `failed`. |
| `…serial` | What the comparison used: the identification number of a meter's label, or the scanned text without surrounding blanks. |
| `…scan.raw` | Exactly what was read or typed. `entered` says which. |
| `…readings[]` | One per register of the job, in the job's order. `value` is a decimal string as typed, never a number. |
| `…photo` | The photo by its digest, with the [measure](@/docs/photo-checks.md) it had and the threshold it was held to; `null` when the job type has no capture for it. `kept` is why it was kept although not sharp. |
| `seals` | The option chosen for seals and calibration marks; `null` when the job type has no such capture or the job failed. |
| `marks[]` | What a person should look at. One code so far: `photo-kept`. |
| `failed_visits[]` | Every failed visit of the job, oldest first, each with attempt, time, [outcome, reason and who is responsible](@/docs/visit.md#a-visit-that-cannot-be-done), the digest of its photo and its note. For a failed job the last entry is the visit that ended it. |

A photo is read at `GET /api/v1/jobs/{id}/photos/{digest}`. It is the stored
JPEG without its metadata, served as a picture and nothing else. With `?w=480` the
answer is a copy 480 pixels wide, made from it, for a small picture on a screen; the
digest always names the stored original.

The document holds only values of the job and of its visits. The keys are
written in the order above, and the digest is over exactly those bytes.

## Compatibility

A field may be added; none is removed or changes its type. The schema leaves
`additionalProperties` open at every level, and a system that reads results
ignores what it does not know. A change of meaning is a new shape with a new
name.

## What is not in it yet

A trusted timestamp, a signature of the device, the type of the new device, a
confirmation by the customer. Each arrives with the feature that produces it, as
an added field. Until then the document says what a Monteur recorded and what
the service measured, and it is not a legal record of the exchange.
