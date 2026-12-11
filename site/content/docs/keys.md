+++
title = "Keys"
description = "The deployment's Ed25519 signing key: the key file, making one, publishing it, rotating it, and the development key."
weight = 82

[extra]
group = "Reference"
+++

A deployment signs its bundles and statements with one Ed25519 key.

## The key file

`record.signing_key_file` names a file that holds the 32-byte seed as 64 hex digits
and nothing else, readable by the service's user alone (mode 0600).
`record.signing_key_valid_from` states the first day it signs. Outside development
mode the service refuses to start when the file is missing, unreadable, not 64 hex
digits, readable by group or others, or the development key. The key never leaves
the service: no answer, log, event or bundle holds it.

```sh
fieldlink record keygen --out /etc/fieldlink/signing.key
```

writes a new file with mode 0600 from the operating system's random source, never
over an existing file, and prints its fingerprint and public key.

## The fingerprint

The **kid** is the first 16 bytes of SHA-256 over the 32-byte public key as 32
lower-case hex digits, shown in groups of four.

## Publishing

`GET /.well-known/fieldlink-keys.json` needs no credential:

```json
{"keys":[{"kid":"…","alg":"Ed25519","public_key":"base64url","valid_from":"2027-01-01","valid_until":null,"development":false}]}
```

The current key comes first, then retired keys, newest first. An auditor pastes
this document, or only the fingerprint, into the [verifier](@/pruefen.md).

## Rotating

Make a new key file, set `record.signing_key_valid_from` to its first day, and list
the old public key under `record.retired_keys` with `valid_from` and `valid_until`:

```toml
[[record.retired_keys]]
public_key  = "base64url of the 32 bytes"
valid_from  = "2027-01-01"
valid_until = "2027-12-31"
```

The old key stays published, so old bundles keep verifying as trusted for the days
it was valid.

## The development key

Development mode signs with a published key: its seed is SHA-256 of the ASCII bytes
`fieldlink-development-key-1`. Its fingerprint is

```text
8eb7 5fb8 64d6 efe8 dbbc 3dd4 3355 c2d4
```

and every bundle, statement and keys document it signs says `development: true`.
The verifier always names it as the development key: it proves nothing.

## The sample key

`acceptance.sample_key`, 64 hex digits, keys the framework's
[sample](@/docs/acceptance.md#marks-and-the-sample). Production refuses to start
without it when a framework samples. It is never logged.
