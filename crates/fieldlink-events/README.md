# fieldlink-events

The CloudEvents 1.0 types fieldlink sends, as constants a receiver can match on
instead of strings. Each type knows its schema URI, its data classification and
whether its `data` is personal. `no_std`, with no dependencies by default.

```rust
use fieldlink_events::{Classification, JOB_CANCELLED, find};

let kind = find("de.fieldlink.job.cancelled").expect("a type fieldlink sends");
assert_eq!(kind, JOB_CANCELLED);
assert_eq!(
    kind.dataschema(),
    "https://fieldlink.dev/schemas/events/v1/de.fieldlink.job.cancelled.json"
);
assert_eq!(kind.classification(), Classification::Confidential);
assert!(kind.personal_data().is_some());
```

`all()` lists the types of this catalogue: jobs, statements and packages, and the
test event. A service declares its own types beside them with
`EventType::declare`, which refuses, at compile time in a `const`, a name outside
`de.fieldlink.` and a `dataschema` with a fragment.

## The envelope

With the `envelope` feature the crate builds and opens events on
[`cloudevents-kit`](https://crates.io/crates/cloudevents-kit). `build` takes every
attribute a receiver relies on as a field, so none can be left out:
`partitionkey`, `correlationid`, the actor (`authtype`, `authid`) and, for a job
or a statement, a ten-digit `sequence`. The type adds `dataschema`,
`dataclassification`, and for personal data `dataregulation` (`GDPR`) and
`datacategory`. `open_as` checks that a received event is of the type, with its
schema, a time, a partition key and a classification.

Opening checks shape, never origin: that an event came from fieldlink is the
transport's to prove, such as a signed webhook.

## Choosing what to receive

A subscription names the events it wants with CloudEvents Subscriptions API
filters over these attributes, never `data`. Every job event:

```json
[{ "prefix": { "type": "de.fieldlink.job." } }]
```

Each type's schema is published at `SCHEMA_BASE` followed by the type and `.json`.
