+++
title = "The record"
description = "One page per job that answers allowed, done and owed, and the bundle: a signed ZIP of the record, its results and photos that anyone verifies offline."
weight = 48

[extra]
group = "The service"
+++

The **record** of a job (<span lang="de">Akte</span> on screen) answers three
questions, each in one German sentence, with its evidence below:

| Question | Answers from |
|---|---|
| <span lang="de">„Durfte er?“</span> | the eligibility of firm and person on the day of each submitted visit, as the service decided it then, with each Nachweis's kind, holder, validity and rule id |
| <span lang="de">„Erledigt?“</span> | the visits with captures, photo digests and measures, the results, the notices, the acceptance, every objection, and for the Auftraggeber the marks |
| <span lang="de">„Was ist geschuldet?“</span> | the money lines with their trace, the statement's week, state, digest, due day and paid day |

An answer is `yes`, `no` or `open`; an open answer names the date that will answer
it. `GET /api/v1/jobs/{id}/record` serves the record to the coordinator and a client
system, `GET /api/v1/firm/jobs/{id}/record` to the firm without the marks. A job has
a record from its first submission or failed visit. It holds no customer name,
address, telephone or e-mail.

{{ <screenshot
  name="akte"
  alt="The record of PM-4712 on the coordinator's screen: three rows, Durfte er?, Erledigt? and Was ist geschuldet?, each with a green check, Ja, and its sentence: Elektro Meier GmbH and Jonas Keller were allowed on 19.11.2026; submitted on 19.11.2026 and accepted on 03.12.2026 by lapse; 38,50 € on the statement of week 49/2026, sealed on 11.12.2026, payable by 25.12.2026. Below, the button Akte herunterladen (ZIP), the link to the verifier and the key's fingerprint marked as the development key."
  caption="The record of a sealed job: the three answers first, the evidence below." /> }}

## The bundle

`GET /api/v1/jobs/{id}/record/bundle` gives one ZIP file, made on request and never
stored. Its entries are stored, not compressed, sorted by name, dated 1980-01-01,
with no extra field and no comment, so equal facts and instant give equal bytes:

| Path | Content |
|---|---|
| `record.html` | the record as a page that opens from disk without network or script and prints on A4 |
| `record.json` | the record as data, without any note a person typed |
| `manifest.json` | every other file with path, size and SHA-256; the job, the deployment, the instant, the key |
| `photos/sha256-{hex}.jpg` | the photos of the latest submission and of failed visits |
| `results/{n}-sha256-{hex}.json` | each result byte for byte as the client's system received it |
| `signature.json` | Ed25519 over `fieldlink-record/1`, a line feed and the manifest's bytes |
| `statement-line.json` | the job's lines and its statement's digest and signature |

What the bundle writes itself (`record.json`, `record.html`, `statement-line.json`)
carries no note a person typed: an objection, a firm's objection to a line and
its answer appear with their codes and labels only. A result document is
included exactly as it was sent, because its digest is the one the
`de.fieldlink.job.submitted` event and the record name; it may hold the Monteur's
note on a kept photo or on a failed visit.

`manifest.json` is canonical JSON: keys sorted, no whitespace, integers only, the
same bytes as RFC 8785 for its content. A bundle is at most 64 MB and 256 entries.

## Verifying

The [verifier](@/pruefen.md) checks a bundle in the browser, with nothing sent
anywhere; the same check runs as `fieldlink record verify` and in the service's
crate. In this order: the archive's structure (no bytes outside entries, local and
central headers agree, no compression, names inside the archive and unique), every
CRC, the manifest in its canonical form, the signature under strict verification,
the path table above (every required file present, nothing else but photos and
results under their names), every file listed with its size and digest, every photo named by its content, and
every result and photo the record names present. A check that could not run says so.

The verdict then compares the key:

| Verdict | When |
|---|---|
| Gültig. Signiert mit dem veröffentlichten Schlüssel … | the key is one of the published keys given, valid on the bundle's day |
| Nicht bestätigt: Die Signatur stimmt, aber der Schlüssel … ist keiner der angegebenen veröffentlichten Schlüssel. | keys were given and none matches: a refusal (✗) |
| Signatur stimmt; ob der Schlüssel der Stadtwerke gehört, ist nicht geprüft. Fingerabdruck zum Vergleich: … | no key was given: a warning (!), never a ✓; compare the fingerprint with the published one |
| Gültig, aber mit dem Entwicklungsschlüssel signiert: nur zum Ausprobieren. | the development key signed it, whatever was given |
| Ungültig: … | a check failed; the first one is named |

The verifier page is also a single file to keep: „Prüfseite als Datei speichern"
on the [verifier](@/pruefen.md) gives `fieldlink-pruefen.html`, which carries its
module and states the module's SHA-256, runs only its own script and reaches no
network. A verifier inside the bundle would prove nothing: it would call its own
forgery valid.

## What a signature proves

That the deployment holding the key recorded these facts, and that nothing changed
since. Not that the work happened as recorded, and not when it was signed: there is
no trusted timestamp. See [keys](@/docs/keys.md).
