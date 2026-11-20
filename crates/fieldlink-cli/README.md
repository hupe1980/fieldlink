# fieldlink-cli

The `fieldlink` command: check a catalogue against its golden tests, show a job
type, ask „Darf er?“ and „Ist es fertig?“ from the terminal, send a list of jobs
to a running `fieldlinkd`, ask it why a firm has a job, print a job's result
document, walk the road of a development service, and export, verify or sign an
Akte.

```text
cargo install --path crates/fieldlink-cli
```

```text
fieldlink catalog check <DIR>
fieldlink catalog show  <DIR> <JOB>
fieldlink eligible <DIR> --job <JOB> --parties <FILE> --on <YYYY-MM-DD> [--person] [--json]
fieldlink complete <DIR> --job <JOB> --facts <FILE> --evidence <FILE> [--json]
fieldlink job import <FILE> --server <URL> [--token-env <VAR>] [--dry-run]
fieldlink job why <REFERENCE> --server <URL> [--token-env <VAR>]
fieldlink job result <REFERENCE> --server <URL> [--token-env <VAR>]
fieldlink play --until <STATE> --server <URL> [--json]
fieldlink akte verify <FILE> [--keys <KEYS>] [--require-published] [--json]
fieldlink akte export [<REFERENCE> | --last] --server <URL> --out <FILE> [--token-env <VAR>]
fieldlink akte keygen --out <FILE>
```

The exit status is the verdict: 0 for yes, 1 for no, 2 when there is no answer.
`akte verify` reads at most 64 MB and needs no network: it checks the archive,
every digest, the signature and the key exactly as the verifier page does.
The `job` commands and `akte export` take the token from the environment variable `--token-env`
names; without it they ask a service in development mode for one.

The [CLI page](https://hupe1980.github.io/fieldlink/docs/cli/) shows each command
with its output and the exit statuses.
