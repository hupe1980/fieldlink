+++
title = "Running the service"
description = "fieldlinkd: every configuration key, checking the files offline, the sign-in proxy that names the coordinator, development mode and what production refuses, the simulated clock, the PostgreSQL roles, probes, metrics and the amd64/arm64 image."
weight = 80

[extra]
group = "Reference"
head_title = "Running fieldlinkd: configuration, development mode, clock and database"
+++

`fieldlinkd` is the daemon: one process, one PostgreSQL database, one
Auftraggeber. It serves the [HTTP interface](@/docs/api.md) and the screens, and
reads the [catalogue](@/docs/catalogue.md) and the
[data directory](@/docs/frameworks.md) at startup. Live checks also read the current site grants.

```text
fieldlinkd [--config <file>]   run the service
fieldlinkd token               print a new random token and its SHA-256 digest
fieldlinkd openapi             print the OpenAPI document
fieldlinkd healthcheck         exit 0 when /readyz on the operations listener says ready
fieldlinkd check               check the catalogue and the data directory, offline
```

## Checking the files

`fieldlinkd check` reads the catalogue and the data directory exactly as a start
does and names every fault, one per line, without a database or a token. It exits
`0` when the service would start, `1` with the faults, `2` on a wrong call. The
directories come from `--catalog` and `--data`, else from `FIELDLINK_CATALOG_DIR` and
`FIELDLINK_DATA_DIR`. `--sites <file>` checks one generated
[`sites.csv`](@/docs/work-requests.md#setting-it-up) alone: every faulty row by its
line, the first 20 and then how many more.

```sh
fieldlinkd check --catalog catalog/example-field-work --data examples/field-work
docker run --rm -v "$PWD/out:/in:ro" ghcr.io/hupe1980/fieldlink-fieldlinkd:0.6 \
  check --sites /in/sites.csv
```

```text
sites.csv:3: Die Adresse ist unvollständig.
sites.csv:4: Der Standort steht schon weiter oben.
```

## Configuration

The configuration is `fieldlinkd.toml` in the working directory, if it exists, or
the file named with `--config`. Every key can also be set as `FIELDLINK_<KEY>`,
and a variable wins over the file. A key in a table is joined with `_`:
`FIELDLINK_TOKENS_COORDINATOR`, `FIELDLINK_SMTP_URL`. Unknown keys in the file
are faults.

| Key | Default | Meaning |
|---|---|---|
| `environment` | `production` | `production` or `development`. |
| `listen` | `127.0.0.1:8080` | The address the service listens on. |
| `ops_listen` | `127.0.0.1:8081` | The [operations listener](#probes-and-metrics): probes and metrics. Another address than `listen`. |
| `public_url` | required; in development `http://<listen>` | The origin offer links are built from, without a path: `https://fieldlink.example`. |
| `database_url` | required | PostgreSQL as the [runtime role](#postgresql). |
| `migration_url` | none | PostgreSQL as the owner role. With it the schema is applied to an empty database. |
| `data_dir` | required | The [data directory](@/docs/frameworks.md). |
| `catalog_dir` | required | The [catalogue](@/docs/catalogue.md). |
| `tokens.coordinator` | required outside development | The SHA-256 digest of the coordinator's [bearer token](@/docs/api.md#credentials-and-roles), 64 hex digits. |
| `tokens.system`, `tokens.subscriber` | development only | Static tokens for a client system and an event reader; production refuses them, since a static secret shared with another platform is no credential there. |
| `machines.issuer`, `machines.audience`, `machines.jwks_file` | none; all three or none | The operator's identity provider: its issuer, fieldlink's audience, and a file with its public keys (a JWK set) that verifies the [access tokens](@/docs/api.md#client-systems) of client systems. Without them no machine caller is admitted. |
| `operator.header` | none | The header the operator's [sign-in proxy](#a-named-coordinator) names the coordinator with, such as `X-Forwarded-User`. With it, a coordinator request without it is refused. |
| `operator.name_header` | none | The header with the person's display name, such as `X-Forwarded-Preferred-Username`; needs `operator.header`. |
| `blob_dir` | required; in development `.blobs` | The directory of photos, one file per digest. It is created for the service's user alone (mode 0700). |
| `webhooks.allow_hosts` | none | `host:port` pairs that may be subscription addresses although they are not public, also over `http`: `["adapter.internal:8443"]`, an IPv6 address in brackets (`"[fd00::5]:8443"`). An entry is exactly that port of that host. As a variable, `FIELDLINK_WEBHOOKS_ALLOW_HOSTS` separates them with commas. |
| `smtp.url` | none | The mail server, such as `smtps://user:password@mail.example`. Required outside development mode, where e-mail otherwise stays in the outbox. |
| `dev_public` | `false` | Lets development mode listen beyond the loopback interface. |
| `clock` | `real` | `real`, or `simulated:<RFC 3339 instant>` in development. |
| `record.signing_key_file` | required outside development | The file of the key that signs [bundles and statements](@/docs/keys.md#the-key-file), readable by the service's user alone. Development mode signs with the [development key](@/docs/keys.md#the-development-key). |
| `record.signing_key_valid_from` | required outside development | The first day the key signs: `2027-01-01`. |
| `record.retired_keys` | none | Keys that signed before, published with their days: `[{ public_key = "<base64url>", valid_from = "2026-01-01", valid_until = "2026-12-31" }]`. |
| `acceptance.sample_key` | required when a framework samples | 64 hex digits, the secret that [picks the sample](@/docs/keys.md#the-sample-key). Never logged or shown. |

```toml
public_url   = "https://fieldlink.example"
database_url = "postgres://fieldlink_app:…@db.internal/fieldlink"
data_dir     = "/etc/fieldlink/data"
catalog_dir  = "/etc/fieldlink/catalog"
blob_dir     = "/var/lib/fieldlink/blobs"

[tokens]
coordinator = "<64 hex digits>"
system      = "<64 hex digits>"

[smtp]
url = "smtps://user:password@mail.example"

[record]
signing_key_file       = "/etc/fieldlink/signing.key"
signing_key_valid_from = "2027-01-01"
```

**Secrets from files.** `database_url`, `migration_url`, `smtp.url`,
`acceptance.sample_key` and the three `tokens` can each come from a file instead,
as Docker and Kubernetes mount secrets: `FIELDLINK_DATABASE_URL_FILE=/run/secrets/db`.
One trailing newline is dropped. Setting both the value and its file is a fault,
and a fault names the setting and the path, never what the file holds. Who may
read the file is the platform's choice; fieldlink does not refuse a mode, since
a mounted secret is often readable by every user of its container.

```sh
FIELDLINK_DATABASE_URL_FILE=/run/secrets/database_url \
FIELDLINK_SMTP_URL_FILE=/run/secrets/smtp_url \
fieldlinkd
```

`fieldlinkd token` prints a new token of 43 characters and its digest. The token
goes to its user once; only the digest is configured. A token shorter than 32
characters is never accepted.

**A configuration with a fault refuses the start and names every fault at once.**
Started with nothing set:

```text
configuration: `public_url` is missing
configuration: `database_url` is missing
configuration: `data_dir` is missing
configuration: `catalog_dir` is missing
configuration: `tokens.coordinator` is missing: outside development mode the coordinator's token is required
```

Logs go to standard output as JSON, one event per line; `LOG_FORMAT=text` prints
short lines instead, and `RUST_LOG` filters. A request is logged by its method,
route template, status and duration, never by its path, query, headers or body: an
offer's path holds its key. On Ctrl-C or `SIGTERM` the service finishes the
requests it has, sends the spans it holds, and stops.

**Traces** are off unless `OTEL_EXPORTER_OTLP_ENDPOINT` is set
(`http://collector:4318`). Then each request is one span over OTLP/HTTP (protobuf)
with `service.name` `fieldlinkd` and `service.namespace` `fieldlink`, named
`<method> <route template>` and carrying `http.request.method`, `http.route` and
`http.response.status_code` only. The other `OTEL_EXPORTER_OTLP_*` variables
(headers, timeout) apply.

## A named coordinator

The coordinator's token stands for a role. To record which person acted, put the
operator's sign-in proxy in front of the Desk: it signs the person in at the
identity provider, holds the coordinator's token itself and adds the person's id
and name to every request. fieldlink believes these headers only beside the
coordinator's token, so the token must never leave the proxy; a request with the
token but without the id header is refused with `401`. The history then names
the person, `GET /api/v1/me` answers `operator`, and an event carries only
`authid` `operator:<id>` (see [the interface](@/docs/api.md#a-named-coordinator)).

```toml
[operator]
header      = "X-Forwarded-User"
name_header = "X-Forwarded-Preferred-Username"
```

A route of Pomerium, for example, that admits the coordinators' group, sets the
token and maps the identity provider's claims to the two headers:

```yaml
jwt_claims_headers:
  X-Forwarded-User: sub
  X-Forwarded-Preferred-Username: name
routes:
  - from: https://desk.fieldlink.example
    to: http://127.0.0.1:8080
    pass_identity_headers: true
    set_request_headers:
      Authorization: Bearer <the coordinator's token>
    policy:
      - allow:
          and:
            - claim/groups: koordination
```

oauth2-proxy sends the same two headers with `--pass-user-headers` and adds the
token through `injectRequestHeaders` of its configuration. Whatever the proxy, it
overwrites these headers when a browser sends them. Client systems and the firms'
links reach the service beside the proxy, with their own credentials.

## Development mode

```sh
just dev
```

starts PostgreSQL in Docker, builds the screens and runs the service on
<http://127.0.0.1:8080/dev> with the mixed sample catalogue and `examples/field-work`.
`environment = "development"` adds, and nothing else does:

- **Tokens and link keys on request.** `GET /api/v1/dev/session?role=` hands
  out the token of `coordinator`, `system` or `subscriber` made at start, so the
  screens and [`fieldlink job`](@/docs/cli.md#job-import) need none configured.
  `role=firm` and `role=monteur` (with `firm=` and `person=`, by default
  `elektro-meier` and `jonas-keller`) make a
  [link key](@/docs/field-app.md#the-two-links) of their own, beside any that was
  mailed or made by the office.
- **The outbox.** `/dev/mail` and `GET /api/v1/dev/mail` show every e-mail as its
  recipient reads it.
- **A clock that can be set**, see [below](#the-simulated-clock).
- **Sample photos and a sample scan** in place of a camera:
  `GET /api/v1/dev/sample-photos` lists six drawn pictures, among them a blurred
  and a dark one, and `GET /api/v1/dev/sample-scan?job=` gives a job's serial as
  typed and as a meter's label holds it. The field app offers both on its photo and
  scan screens.
- **A receiver for webhooks.** `POST /api/v1/dev/sink` takes a delivery, checks
  its signature and keeps the last 100; `/dev/empfaenger` shows them. The
  service's own address is an allowed
  [subscription address](@/docs/webhooks.md#the-address), and `?fail=1` in it
  makes the receiver answer `500`.
- **A reset.** `POST /api/v1/dev/reset` empties everything: jobs, packages,
  uploads, remembered mappings, events, mail, visits with their photos, results,
  assignments, links, subscriptions with their deliveries and the receiver, and
  puts a simulated clock back to its start.
- **The sample list** at `GET /api/v1/dev/sample-list`.
- **The road in one call.** `POST /api/v1/dev/play` takes a job of the sample
  list from import to `submitted`, `accepted` or a sealed statement, moving the
  clock and running the passes as it goes;
  [`fieldlink play`](@/docs/cli.md#play) calls it.
- **Data for the performance budgets.** `POST /api/v1/dev/seed-performance`
  stores 60 jobs waiting for acceptance, 500 accepted ones and a job with ten
  photos.
- **The development key.** Bundles and statements are signed with a key whose
  seed is public; every verifier says so.
- `/openapi.json` without a credential.

Because these routes ask for no credential, development mode answers only under
its own host: the `listen` address, `localhost` or `127.0.0.1` with its port, or
the host of `public_url`. A request under another `Host` is `403 forbidden`. A
proxy in front of it, such as the screens' development server, passes the
service's own host on.

The routes that change something (the clock, the reset, the receiver) refuse a request a
browser marks as coming from another site, so a page open beside the screens
cannot empty the database.

Outside development mode these addresses answer `404`.

Development mode listens on the loopback interface only: anyone who reaches it
can get the coordinator's token. A `listen` beyond loopback is refused unless
`dev_public = true`.

## What production refuses

`environment = "production"` is the default, so a service that is not told
otherwise is closed. It refuses to start

- without `tokens.coordinator`, a digest of 64 hex digits;
- with `tokens.system` or `tokens.subscriber`: a client system brings an access
  token of the operator's identity provider instead (`machines.*`);
- with a `public_url` that does not begin with `https://`, because offer links
  are built from it;
- with a simulated `clock`;
- without `record.signing_key_file` and `record.signing_key_valid_from`, with a key
  file that others may read or that holds the development key;
- without `acceptance.sample_key` while a framework samples.

```text
configuration: `public_url` must begin with https:// outside development mode: offer links are built from it
configuration: `tokens.coordinator` is the SHA-256 digest of a token of at least 32 characters, written as 64 hex digits; `fieldlinkd token` prints a token and its digest
configuration: a simulated `clock` exists only in development mode
configuration: `record.signing_key_file` is missing: outside development mode bundles and statements are signed with the deployment's own key; `fieldlink record keygen` makes one
configuration: `record.signing_key_valid_from` is missing: the first day the key signs
```

While it runs, a request that a proxy marks as plain HTTP
(`X-Forwarded-Proto: http`) is refused with `401` before its token is looked at.
The service speaks HTTP itself; TLS ends at a proxy in front of it. Outbound TLS
(deliveries, mail, the `fieldlink` command) uses one provider, aws-lc-rs, which
offers the post-quantum hybrid `X25519MLKEM768` first.

## The simulated clock

Every time the service uses comes from one clock and is bound into its queries;
no SQL statement reads the database's clock. A simulated clock therefore moves
everything at once: today, answer deadlines, the times in history and events.

`clock = "simulated:2026-11-19T08:00:00+01:00"` starts the clock at that instant;
from there it runs at the speed of the real one. Its distance from the system
clock is kept in the database, so a restart continues where the clock was.

```sh
curl -s -X POST -H 'Content-Type: application/json' -d '{"days":8}' \
  http://127.0.0.1:8080/api/v1/dev/clock/advance
```

```json
{"now":"2026-11-27T07:01:08Z","simulated":true}
```

`POST /api/v1/dev/clock/advance` takes `days` and `hours`,
`PUT /api/v1/dev/clock` takes `{ "now": "<RFC 3339>" }`. Both then run what time
does on its own, so an offer whose deadline has passed is
[unplaced](@/docs/packages.md#the-deadline) when the request returns. `/dev` has
buttons for it.

## What time does

Every half minute the service

- unplaces offers whose answer deadline has passed,
- forgets uploads that were not committed within seven days,
- forgets [idempotency keys](@/docs/api.md#idempotency-key) older than 24 hours,
- hands unsent e-mail to the mail server, and gives up on one that
  [cannot be delivered](@/docs/packages.md#the-call-off).

Each pass is safe to run again and from several processes.

## PostgreSQL

The service uses two roles.

| Role | Key | What it may do |
|---|---|---|
| owner | `migration_url` | Owns the tables. Applies the schema to an empty database. |
| runtime | `database_url` | Logs in, reads and writes the rows the schema grants it, and owns nothing: it cannot alter a table, a trigger or a grant. |

`compose.yaml` and `deploy/postgres/init.sql` set both up for development as
`fieldlink_owner` and `fieldlink_app`.

[`schema.sql`](https://github.com/hupe1980/fieldlink/blob/main/services/fieldlinkd/schema.sql)
is the whole schema. At start the service applies it to an empty database through
`migration_url` and keeps its digest; without `migration_url` an empty database
stops the start. A database made from another version of the schema is refused:
there are no migrations, the database is made anew (`just db-reset` in
development).

- A job's history and the events are append-only. The runtime role is granted
  `SELECT` and `INSERT` on them, and a trigger refuses `UPDATE` and `DELETE` from
  every role.
- Of an offer key only the SHA-256 digest is stored.
- In production the service does not keep the owner's connection after the start.

## Probes and metrics

They are served on the operations listener (`ops_listen`, loopback by default),
never on the public port, and need no credential. Bind it where only the
monitoring system reaches it.

| Address | Answer |
|---|---|
| `GET /livez` | `200` while the process runs. |
| `GET /readyz` | `200` when the database answers, else `503` with the code `unavailable`. |
| `GET /metrics` | Prometheus text 0.0.4. |

| Metric | Type | Labels |
|---|---|---|
| `fieldlink_http_server_requests_total` | counter | `method`, `route`, `status` |
| `fieldlink_http_server_request_duration_seconds` | histogram, 5 ms to 10 s | `method`, `route`, `status` |
| `fieldlink_delivery_backlog` | gauge, read at scrape time | none: deliveries queued for an active subscription and waiting to be sent |

`route` is the route's template (`/api/v1/jobs/{id}`), or `unmatched` for every
path no route matches; no label carries an id, a key or a query.

## The image

The repository's `Dockerfile` builds one image with `fieldlinkd`, the `fieldlink`
command and the screens, from base images pinned by digest and with locked
dependencies. It runs as a non-root user, listens on `0.0.0.0:8080`, keeps photos
in the volume `/var/lib/fieldlink`, and carries the sample catalogue and data
directory under `/usr/share/fieldlink`. A deployment mounts its own and sets
`FIELDLINK_DATA_DIR` and `FIELDLINK_CATALOG_DIR`, with every other key of the
[configuration](#configuration) as an environment variable.

```sh
docker build -t fieldlink .
just demo        # the image in development mode against the compose database
just demo-down   # stop it and forget its data
```

`just demo` starts the `app` profile of `compose.yaml` beside its PostgreSQL;
open <http://127.0.0.1:8080/dev>. The image has no shell: its health check is
`fieldlinkd healthcheck`, which asks `/readyz` on `FIELDLINK_OPS_LISTEN` inside the
container. To scrape the metrics from outside, set
`FIELDLINK_OPS_LISTEN=0.0.0.0:8081` and publish that port to the monitoring
network only.

Each release publishes the image as `ghcr.io/hupe1980/fieldlink-fieldlinkd`
(tagged with the version and with its minor, `0.6`) for `linux/amd64` and
`linux/arm64`, each built natively, so an Apple computer runs it without emulation.
Every platform carries an SPDX SBOM and a build provenance; the tag's index carries a
Sigstore-signed attestation. Check an image before running it:

```sh
gh attestation verify oci://ghcr.io/hupe1980/fieldlink-fieldlinkd:0.6 --owner hupe1980
```
