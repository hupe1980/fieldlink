+++
title = "Webhooks"
description = "Subscriptions that send events to another system: the signed request, how a receiver verifies it with a runnable example, answers, the retry schedule, order and duplicates, and which addresses are allowed."
weight = 72

[extra]
group = "Reference"
head_title = "Webhooks: signed deliveries, verification, retries and the address rule"
+++

A **subscription** (<span lang="de">Abo</span>) sends the
[events](@/docs/api.md#events) it matches to an address of another system. The
request follows the Standard Webhooks specification 1.0.0 and its body is the
CloudEvents 1.0 envelope. fieldlink claims those two and not the CloudEvents
HTTP webhook note: there is no `OPTIONS` handshake and no bearer token.

Subscriptions are the coordinator's, on „Abos“ or under
`/api/v1/subscriptions`. At most 20 exist.

```sh
curl -s -X POST http://127.0.0.1:8080/api/v1/subscriptions \
  -H "Authorization: Bearer $TOKEN" -H "content-type: application/json" \
  -d '{"name":"Abrechnung","url":"http://127.0.0.1:8080/api/v1/dev/sink","filters":[{"any":[{"prefix":{"type":"de.fieldlink.job."}},{"prefix":{"type":"de.fieldlink.visit."}}]}]}'
```

```json
{"subscription":{"id":"01a1f71f-72b1-72d4-b0d5-35efcc0c30fb","name":"Abrechnung","url":"http://127.0.0.1:8080/api/v1/dev/sink","filters":[{"any":[{"prefix":{"type":"de.fieldlink.job."}},{"prefix":{"type":"de.fieldlink.visit."}}]}],"state":"active","paused":null,"created_at":"2026-11-19T07:00:10Z","secret_renewed_at":null,"previous_secret_until":null,"pending":0,"failed":0,"last_delivered_at":null},"secret":"whsec_…"}
```

The address here is the [test receiver](#the-test-event-and-the-log) of
development mode; the secret is cut short.

`filters` holds 1 to 10 filters of the CloudEvents Subscriptions API, at most
4 KiB as JSON. **All of them must hold**, so two areas go into one `any`, as
above. A filter sees the envelope's attributes and never `data`:

| Dialect | Example |
|---|---|
| `prefix` | `{"prefix": {"type": "de.fieldlink."}}`: every event |
| `exact` | `{"exact": {"dataschema": "urn:open-utility-stack:appointment:1"}}`: every appointment fact |
| `suffix` | `{"suffix": {"type": ".cancelled"}}` |
| `all`, `any`, `not` | `{"not": {"exact": {"type": "de.fieldlink.package.offered"}}}` |
| `sql` (or `cesql`) | `{"sql": "subject LIKE 'PM-%' AND type <> 'de.fieldlink.job.created'"}` |

A filter that cannot be evaluated is refused with `invalid-filter` at
`/filters/{i}` and a sentence: an unknown dialect, an empty `any` or `all`, an
empty value, a CESQL expression that does not parse (with its position), or one
nested deeper than 32 levels. Nothing is skipped silently. The answer gives the
filters as the service evaluates them: `cesql` reads `sql`. On „Abos“ the Desk
makes the `prefix` filters from the areas ticked; „Eigener Filter“ takes the JSON.

The answer
holds the **secret**, `whsec_` and 32 random bytes in base64. It is shown by this
answer and by a renewal and by nothing else. After a renewal
(`POST …/{id}/secret`) the previous secret signs for 24 more hours beside the new
one.

A subscription starts with the next event. Nothing older is sent unless it is
replayed.

## The request

```http
POST /api/v1/dev/sink HTTP/1.1
content-type: application/cloudevents+json; charset=utf-8
user-agent: fieldlink-webhooks/1
webhook-id: 01a1f71f-dc6e-75a6-b1e7-fa5041888871
webhook-timestamp: 1795071637
webhook-signature: v1,fjtut1H8R1JQg6TtrVhPB/2sVIKqclYIQKzMVtropOI=

{"specversion":"1.0","id":"01a1f71f-dc6e-75a6-b1e7-fa5041888871","source":"urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt","type":"de.fieldlink.job.submitted","time":"2026-11-19T07:00:37.828088Z","subject":"PM-4712","datacontenttype":"application/json","dataschema":"urn:open-utility-stack:appointment:1","dataclassification":"confidential","dataregulation":"GDPR","datacategory":"standard","sequence":"0000000003","partitionkey":"PM-4712","correlationid":"01a1f71f-dc60-7a3b-9e21-5f0c8d4b7a16","authtype":"app_user","authid":"firm:elektro-meier","data":{"profile":"appointment@1","client_reference":"PM-4712","appointment":{"id":"01a1f71f-98ab-77e9-b0da-4b0e021c8beb"},"status":"completed","on":{"date":"2026-11-19","zone":"Europe/Berlin"},"performer":"Elektro Meier GmbH","extensions":{"de.fieldlink":{"attempt":1,"ended_at":"2026-11-19T07:00:37Z","firm":"elektro-meier","held":false,"job_id":"01a1f71f-49cd-7412-8837-863437dfed00","marks":[],"result":{"digest":"sha256:15cdd337c1e8bc72ce8112372a480ea164094865d1797a79f055f36acca8ab87","href":"http://127.0.0.1:8080/api/v1/jobs/01a1f71f-49cd-7412-8837-863437dfed00/results/01a1f71f-98ab-77e9-b0da-4b0e021c8beb","shape":"device-change.v1"},"started_at":"2026-11-19T07:00:20Z","visit_id":"01a1f71f-98ab-77e9-b0da-4b0e021c8beb"}}}}
```

| Header | Value |
|---|---|
| `webhook-id` | The event's `id`. The same on every retry and on a replay. |
| `webhook-timestamp` | Unix seconds of this attempt, by the service's clock. |
| `webhook-signature` | `v1,` and the base64 of HMAC-SHA256 over `{webhook-id}.{webhook-timestamp}.{body}`. The key is the secret's bytes: the base64 after `whsec_`, decoded. Within 24 hours of a renewal there are two signatures separated by one blank, the new secret's first. |

The body is the envelope as `GET /api/v1/events` gives it, stored once for the
delivery and sent unchanged on every attempt. The request follows no redirect,
uses no proxy of the environment and verifies the receiver's certificate.

## Verifying a delivery

A receiver reads the raw body, refuses a timestamp more than five minutes from
its own clock, computes the signature and compares it in constant time with each
`v1` entry of the header. This is all of it, with Python's standard library:

```python
import base64
import hashlib
import hmac
import sys
import time


def verify(secret, webhook_id, timestamp, body, signatures, now=None, tolerance=300):
    """True if `body` (bytes) was signed with `secret` for this id and time."""
    if not secret.startswith("whsec_") or not timestamp.isascii() or not timestamp.isdigit():
        return False
    now = time.time() if now is None else now
    if abs(now - int(timestamp)) > tolerance:
        return False
    key = base64.b64decode(secret[len("whsec_"):])
    signed = webhook_id.encode() + b"." + timestamp.encode() + b"." + body
    expected = base64.b64encode(hmac.new(key, signed, hashlib.sha256).digest()).decode()
    return any(
        hmac.compare_digest(expected, entry[len("v1,"):])
        for entry in signatures.split(" ")
        if entry.startswith("v1,")
    )


if __name__ == "__main__":
    # verify.py <secret> <webhook-id> <webhook-timestamp> <webhook-signature> [now] < body
    secret, webhook_id, timestamp, signatures = sys.argv[1:5]
    now = float(sys.argv[5]) if len(sys.argv) > 5 else None
    ok = verify(secret, webhook_id, timestamp, sys.stdin.buffer.read(), signatures, now)
    sys.exit(0 if ok else 1)
```

A test of the repository runs this block as written against a delivery it
captured, and against the same delivery with a changed body, timestamp and
secret and with a clock six minutes off. In Rust the same check is
`fieldlink_service::webhooks::verify`.

Then:

- Treat `webhook-id` as the idempotency key. An id seen before is acknowledged
  and ignored.
- Answer `2xx` within 15 seconds and do the work afterwards.
- For a job or a statement, order by `sequence`: ten digits padded with zeros,
  so a plain string comparison is the right one. When in doubt, read the job.

## Answers

| Answer | Means | Then |
|---|---|---|
| `2xx` | Delivered. | |
| `410` | The address is gone. | The delivery fails and the subscription is paused. |
| `429` or `503` with `retry-after` (seconds or a date) | Wait. | The next attempt is no earlier than that, at most 24 hours on. |
| Any other status, `3xx` included | A failed attempt. | The next step of the schedule. |
| No answer in 15 s, no connection in 5 s, a certificate that does not verify | A failed attempt. | The next step of the schedule. |
| The address fails [the rule](#the-address) at the attempt | A failed attempt, and no request is sent. | The next step of the schedule. |

Nothing of an answer is kept but the status. Its body is read only when the
answer declares a length of at most 1,024 bytes; otherwise the connection is
closed unread.

## The schedule

The first attempt is made at once. After a failed one the next follows after
5 s, 5 min, 30 min, 2 h, 5 h, 10 h, 14 h, 20 h and 24 h: ten attempts over about
three days and three hours. Each wait is lengthened by up to a tenth, which the
delivery's id decides.

When the tenth attempt fails the delivery is `failed` and the subscription is
**paused**; the coordinator's Eingang shows „Abo … angehalten“. A paused
subscription receives nothing and collects nothing. After „Fortsetzen“ new events
flow, and what was missed is sent with a replay:

```sh
curl -s -X POST http://127.0.0.1:8080/api/v1/subscriptions/$ID/replay \
  -H "Authorization: Bearer $TOKEN" -H "content-type: application/json" -d '{"after": 4120}'
```

`after` is a position of the event log, the `next` of an
[event read](@/docs/api.md#events). A replay queues at most 10,000 events. One
delivery is sent again with `POST …/deliveries/{delivery_id}/redeliver`; a test
event is not (`wrong-state`), it is sent anew.

## Order and duplicates

- For one subscription, a delivery is not attempted while an earlier one with the
  same `subject` is waiting. The events of a job therefore arrive in order, and a
  job's later events wait behind its failed one. Events of different jobs do not
  wait for one another and may arrive in any order.
- Delivery is at least once. A lost answer or a replay shows an event again;
  `webhook-id` tells.
- Two requests at a time go to one subscription, sixteen in all. Each
  subscription is sent to on its own: a receiver that does not answer delays
  nobody else's deliveries.

## The address

An address is `https`, has no user name or password, has at most 2,000
characters, and its host is public: the address it is, or **every** address its
name resolves to, lies outside loopback, private, link-local, carrier-grade NAT,
unique-local, multicast, unspecified, reserved and documentation ranges, and is
no IPv4 address embedded in IPv6. The rule is applied when a subscription is
made or changed and again at every attempt, and the connection goes to an
address that was checked for that attempt.

| `faults[].code` | Sentence |
|---|---|
| `not-https` | Die Adresse muss mit https beginnen. |
| `credentials` | Die Adresse darf keine Zugangsdaten enthalten. |
| `no-host` | Die Adresse nennt keinen Rechner. |
| `not-public` | Diese Adresse ist nicht öffentlich erreichbar. Interne Adressen trägt der Betrieb in der Konfiguration ein. |
| `too-long` | Die Adresse hat höchstens 2.000 Zeichen. |

The refusal is `422 address-refused` with the fault at `/url`. A deployment
whose receiver is inside its own network lists it in
[`webhooks.allow_hosts`](@/docs/running.md#configuration), as `host:port`; a
listed pair may also be `http`. An entry is that host on that port: another port
of a listed name is held to the rule above.

## The test event and the log

`POST /api/v1/subscriptions/{id}/ping` („Test senden“) sends one
`de.fieldlink.test.ping` with `data: {}` and the subscription's id as `subject`,
signed like any other, once, and
answers with status and duration. It never counts against the subscription and
is sent to a paused one too. It is in the delivery log and never in the event
log.

```json
{"delivered":true,"status":204,"duration_ms":2,"error":null,"delivery_id":"01a1f71f-72c4-70b6-8a19-985ce475f91f"}
```

`GET /api/v1/subscriptions/{id}/deliveries` lists the deliveries, newest first,
each with its state, its attempts and the next attempt; a delivery's own route
adds every try with time, status, duration and an error code (`timeout`,
`connect`, `tls`, `address-refused`, `redirect`, `status`, `gone`). The log holds
no header and no body of an answer, and reaches back 30 days.

In [development mode](@/docs/running.md#development-mode) the service has a
receiver of its own, `/api/v1/dev/sink`, and its own address is an allowed host.
The page `/dev/empfaenger` shows what arrived and whether its signature is
valid.
