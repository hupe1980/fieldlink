# fieldlink

The `fieldlink` command: check a catalogue against its golden tests, show a job
type, ask „Darf er?“ and „Ist es fertig?“ from the terminal, send a list of jobs
to a running `fieldlinkd`, ask it why a firm has a job, print a job's result
document, check a receiver handoff offline, walk a development service through
a job, and export, verify or sign a job's record.

```text
cargo install fieldlink
```

```text
fieldlink catalog check <DIR>
fieldlink catalog show  <DIR> <JOB>
fieldlink eligible <DIR> --job <JOB> --parties <FILE> --on <YYYY-MM-DD> [--person] [--json]
fieldlink complete <DIR> --job <JOB> --facts <FILE> --evidence <FILE> [--json]
fieldlink job import <FILE> --server <URL> [--token-env <VAR>] [--dry-run]
fieldlink job why <REFERENCE> --server <URL> [--token-env <VAR>]
fieldlink job result <REFERENCE> [--visit <VISIT_ID>] --server <URL> [--token-env <VAR>]
fieldlink posting check <TRIAL_DIR> [--catalog <DIR>] [--expect] [--json]
fieldlink play --until <STATE> --server <URL> [--json]
fieldlink record verify <FILE> [--keys <KEYS>] [--require-published] [--json]
fieldlink record export [<REFERENCE> | --last] --server <URL> --out <FILE> [--token-env <VAR>]
fieldlink record keygen --out <FILE>
```

The exit status is the verdict: 0 for yes, 1 for no, 2 when there is no answer.
`record verify` reads at most 64 MB and needs no network: it checks the archive,
every digest, the signature and the key exactly as the verifier page does.
The `job` commands and `record export` take the token from the environment variable `--token-env`
names; without it they ask a service in development mode for one.

From the repository root, run the synthetic receiver suite:

```sh
fieldlink posting check examples/field-work/receiver-conformance --expect --json
```

`posting check` compares stored results with locally supplied receiver records.
The default mode exits 0 when every case confirms its business outcome.
`--expect` exits 0 when every case matches its expected verdict and counts,
including deliberate rejections. Both modes exit 1 on a failed check or 2 when
the bundle or catalogue cannot be processed.

The [CLI page](https://hupe1980.github.io/fieldlink/docs/cli/) shows each command
with its output and the exit statuses.
