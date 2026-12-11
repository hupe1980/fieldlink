+++
title = "Build your own service"
description = "fieldlinkd is one way to compose fieldlink's crates. Use the decisions, the events or the service kit in your own Rust service, or replace fieldlink behind the Open Utility Stack's contracts."
weight = 95

[extra]
group = "Reference"
head_title = "Build your own field-work service on fieldlink's crates"
+++

`fieldlinkd` is a reference implementation: run it as it is, or build your own service
from the crates it is made of. All are on crates.io under MIT or Apache-2.0.

| You want | Use |
|---|---|
| „Darf er?“, „Ist es fertig?“, the statement and the signed record, inside your own system | [`fieldlink-core`](https://docs.rs/fieldlink-core): no I/O, no clock, also as WebAssembly |
| to receive fieldlink's events | [`fieldlink-events`](https://docs.rs/fieldlink-events): each type with its schema and classification, `no_std` |
| a daemon with the same configuration, refusals, idempotency, signed webhooks and probes | [`fieldlink-service`](https://docs.rs/fieldlink-service), starting from its example `minimal` |
| the decisions in a script or a pipeline | the [`fieldlink` command](@/docs/cli.md): its exit status is the verdict |

```rust
use fieldlink_events::{Classification, JOB_ACCEPTED, find};

fn main() {
    let kind = find("de.fieldlink.job.accepted").expect("a type fieldlink sends");
    assert_eq!(kind, JOB_ACCEPTED);
    assert_eq!(kind.classification(), Classification::Confidential);
}
```

## Replacing one side

The documents between systems are the Open Utility Stack's
[role contracts](https://hupe1980.github.io/open-utility-stack/docs/contracts/), not
fieldlink's own. A service that speaks them can take fieldlink's place, and any system
that speaks them can work beside it:

| Contract | Direction | Where |
|---|---|---|
| `work-request@1` | received, and answered with events | [Work requests](@/docs/work-requests.md) |
| `appointment@1` | sent: a day agreed, a visit done, failed or called off | [Events](@/docs/api.md#events) |
| `erasure@1` | received, and answered with its Confirmation | [Erasure](@/docs/api.md#erasure) |

[`schemas/contracts`](https://github.com/hupe1980/fieldlink/tree/main/schemas/contracts)
holds the schemas and
[`tests/contracts`](https://github.com/hupe1980/fieldlink/tree/main/tests/contracts) a
sample of each document fieldlink sends.
