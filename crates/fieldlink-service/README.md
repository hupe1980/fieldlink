# fieldlink-service

The kit a fieldlink daemon is built from. It is the one crate under `crates/` that
reads a clock, a socket or the environment, and it holds no domain: nothing here
knows what a job or a package is.

| Module | What it owns |
|---|---|
| `config` | `fieldlinkd.toml` and `FIELDLINK_*`; a secret also from the file `FIELDLINK_<NAME>_FILE` names, as container secrets are mounted; every fault of a configuration at once |
| `clock` | the only read of the wall clock; a simulated clock keeps its offset in the `clock` table |
| `auth` | bearer tokens as SHA-256 digests, the roles `coordinator`, `system` and `subscriber`, link keys through a lookup the daemon gives, the operator's sign-in proxy headers beside the coordinator's token, the credential layer, the actor and the extractors of each kind |
| `links` | the keys of a firm's and a Monteur's link: minted from 32 random bytes, stored and found by their digest |
| `signing` | the Ed25519 key that signs bundles and statements: loaded from a file the service's user alone may read, refused when it is the development key outside development mode; `keygen` writes one with mode 0600; `Debug` shows the fingerprint only |
| `problem` | RFC 9457 refusals: `type`, `title`, `status`, `detail`, `code`, `faults` |
| `events` | the `event` table (appended in the change's transaction, read in order) with each type's schema and classification, and the CloudEvents 1.0 envelope built by [`fieldlink-events`](https://crates.io/crates/fieldlink-events): `partitionkey`, a ten-digit `sequence`, `correlationid`, `causationid`, `authtype` and `authid`. An envelope the kit refuses fails the append, never a reader |
| `idempotency` | the `Idempotency-Key` layer for `POST` |
| `blobs` | files named by the SHA-256 of their bytes, for the service's user alone, hashed again when read |
| `webhooks` | the secret, the signature and the verification of a delivery as Standard Webhooks describes them |
| `outbound` | which address a request may leave for, a client that connects only to an address checked for the attempt, and the one TLS provider (aws-lc-rs, `X25519MLKEM768` first) |
| `health` · `ops` | the operations listener: `/livez`, `/readyz`, `/metrics` with gauges read from the database at scrape time |
| `metrics` | the request counter and duration histogram by method, route template and status, as Prometheus text |
| `telemetry` | logging (`LOG_FORMAT`, `RUST_LOG`), OTLP traces when `OTEL_EXPORTER_OTLP_ENDPOINT` is set, and the request log, span and sample that name route templates only |
| `db` · `tx` | pools, the transaction |
| `shutdown` | draining on Ctrl-C and `SIGTERM` |

## Rules it keeps

- **Every time is the clock's.** Queries bind `clock.now()`; no SQL reads the
  database's clock. `cargo xtask check-queries` guards it.
- **A token is a credential only in the `Authorization` header.** Digests are
  compared in full, so timing says nothing about a guess. A token shorter than 32
  characters is never accepted, whatever digest is configured.
- **Deny by default.** A handler that asks for a `Principal` outside the credential
  layer answers `401`.
- **Logs carry ids, codes and counts.** The request log writes the route template,
  never the path, the query, a header or a body; a database error is logged by its
  kind and SQLSTATE, never by its message.
- **An event names who acted by id only.** `authid` is `operator:<id>`, a
  token's digest prefix, a machine's subject or `firm:<id>`; a Monteur's work
  names the firm, and no display name enters an event. The operator's headers
  are believed only beside the coordinator's token.
- **A key is stored as its digest.** A link key and a file are found by SHA-256;
  what opens something is never in a table. The signing key and the sample key
  live in the configuration and the key file alone, and are never logged.
- **No request leaves for an address that is not public**, unless the deployment
  lists its host and port. A name is checked when it is resolved, every address
  of it, and the connection goes to what was checked; no redirect is followed and
  no proxy of the environment is used.

The tables the kit reads and writes (`clock`, `event`, `idempotency_key`) are part
of the daemon's one schema file.

## A daemon on the kit

`examples/minimal.rs` is a public port that refuses as
RFC 9457 problems and logs route templates, and the operations listener with
`/livez`, `/readyz` and a gauge on `/metrics`, both draining on `SIGTERM`:

```sh
DATABASE_URL=postgres://… cargo run -p fieldlink-service --example minimal
curl -i 127.0.0.1:8080/nothing
curl 127.0.0.1:8081/readyz
```
