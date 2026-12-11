+++
title = "The result document"
description = "Versioned visit results, schema and payload digests, and offline receiver checks for contracted field work."
weight = 62

[extra]
group = "The service"
head_title = "Visit result contracts and immutable receipts"
+++

A completed job or a terminal failure produces one JSON document for the closing visit.
A later rework visit can produce another. The submission, failure and acceptance events
carry the shape, digest and visit-specific URL. The receiver reads it with its system
credential and hashes the response body before parsing or formatting it.

```sh
curl --fail --silent --show-error -H "Authorization: Bearer $TOKEN" \
  "$FIELDLINK_URL/api/v1/jobs/$JOB/results/$VISIT" --output result.json
shasum -a 256 result.json
```

The response carries a quoted `ETag` containing `sha256:` and 64 lowercase hex digits.
`GET /api/v1/jobs/{id}/result` reads the latest result. Before the first receipt it
answers `404 not-found`. For replay, use the URL from the event or pass the visit ID
to the [CLI](@/docs/cli.md#job-result).

| Result shape | Successful capture | Terminal failure |
|---|---|---|
| [work-report.v1](../../schemas/results/work-report.v1.json) | Catalogue-selected text and choices in capture order. Each observation names the capture, kind and value. | The closing visit, recorded outcome, reason and responsible party. |
| [repair.v1](../../schemas/results/repair.v1.json) | A repair outcome and the technician's test reference. The receiver can distinguish restored service from a required follow-up. | The closing visit, recorded outcome, reason and responsible party. |
| [commissioning.v1](../../schemas/results/commissioning.v1.json) | The original device record as base64 and the SHA-256 digest of its decoded bytes. | The closing visit, recorded outcome, reason and responsible party. |
| [device-change.v1](../../schemas/results/device-change.v1.json) | The removed and installed devices, readings and evidence, and the new device's `plate` where the job type records it. | The history of failed visits through the final attempt. |

For commissioning, the service checks the closed record format and limits the decoded
file to 4,096 bytes. The receiver verifies the signature over the original payload
against its trusted device key. Enrolment credentials belong to the device provider.
Keep them out of job documents, capture values and device records. The technician
and firm see a capture summary. The coordinator and system can fetch the result
and its signed record bundle.

## Receiver conformance

A receiver rehearsal compares the event, stored bytes and an independent local
observation for the same visit. Three digests answer different questions.

| Digest | What it identifies |
|---|---|
| `input_schema_digest` | The exact bytes of the published [single-job input schema](../../schemas/jobs/job.v1.json). Validate one order with this schema, then apply the pinned catalogue’s rules. |
| Mapping `scope.schema_digest` | The exact result schema for this job type and shape. |
| Revision `digest` | The stored result bytes for this visit, including any final newline. The event and receiver observation must identify those bytes. |

For example, retrieving a newer visit after rework gives a different result
digest. Keep the older visit available under its own identity and link the
correction to its predecessor. The bundled exchange and repair examples
exercise this handoff locally. [Run the receiver check](@/docs/cli.md#posting-check)

## device-change.v1

The exchange contract's JSON Schema (draft 2020-12) is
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
| `visit` | The submitted visit; `null` when the job failed. `started_at` and `ended_at` are the service's clock at the start and at the accepted submission, never rounded; `finished_at`, when the phone sent one, is when the Monteur finished by the phone, checked against the start and the service's clock. |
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

The exchange records what the Monteur captured and the service measured. The
visit times are service timestamps. Device attestation, a trusted timestamp and
customer confirmation each require separate evidence.

## Schema versions

Each job pins its result shape and schema. The exchange schema permits additive
fields. The other shapes specify their own field rules. A receiver validates
the pinned schema and interprets only the fields its mapping declares. A changed
contract gets a new shape identifier.
