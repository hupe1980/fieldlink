# fieldlink-service

The kit a fieldlink daemon is built from. It is the one crate under `crates/` that
reads a clock, a socket or the environment, and it holds no domain: nothing here
knows what a job or a Paket is.

| Module | What it owns |
|---|---|
| `config` | `fieldlinkd.toml` and `FIELDLINK_*`; every fault of a configuration at once |
| `clock` | the only read of the wall clock; a simulated clock keeps its offset in the `clock` table |
| `auth` | bearer tokens as SHA-256 digests, the roles `coordinator`, `system` and `subscriber`, link keys through a lookup the daemon gives, the credential layer and the extractors of each kind |
| `links` | the keys of a firm's and a Monteur's link: minted from 32 random bytes, stored and found by their digest |
| `signing` | the Ed25519 key that signs bundles and statements: loaded from a file the service's user alone may read, refused when it is the development key outside development mode; `keygen` writes one with mode 0600; `Debug` shows the fingerprint only |
| `problem` | RFC 9457 refusals: `type`, `title`, `status`, `detail`, `code`, `faults` |
| `events` | the catalogue of event types, the `event` table (appended in the change's transaction, read in order) and the CloudEvents 1.0 envelope |
| `idempotency` | the `Idempotency-Key` layer for `POST` |
| `blobs` | files named by the SHA-256 of their bytes, for the service's user alone, hashed again when read |
| `webhooks` | the secret, the signature and the verification of a delivery as Standard Webhooks describes them |
| `outbound` | which address a request may leave for, and a client that connects only to an address checked for the attempt |
| `health` | `/health/live` and `/health/ready` |
| `telemetry` | logging, and the request log that names route templates only |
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
- **A key is stored as its digest.** A link key and a file are found by SHA-256;
  what opens something is never in a table. The signing key and the sample key
  live in the configuration and the key file alone, and are never logged.
- **No request leaves for an address that is not public**, unless the deployment
  lists its host and port. A name is checked when it is resolved, every address
  of it, and the connection goes to what was checked; no redirect is followed and
  no proxy of the environment is used.

The tables the kit reads and writes (`clock`, `event`, `idempotency_key`) are part
of the daemon's one schema file.
