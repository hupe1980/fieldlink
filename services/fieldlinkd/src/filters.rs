//! A subscription's CloudEvents Subscriptions API filters, as `cloudevents-kit`
//! parses and evaluates them: refused when invalid, never skipped, and evaluated on
//! the envelope without `data`.

use cloudevents_kit::filter::{Filter, FilterProblem, Filters};
use cloudevents_kit::{Limits, Refusal};
use fieldlink_core::explain::FilterFault;
use fieldlink_service::events::StoredEvent;
use serde_json::Value;

/// One filter of a request, parsed alone so that a refusal names its position.
pub fn parse(filter: &Value) -> Result<Filter, FilterFault> {
    Filter::parse_with(&Limits::DEFAULT, &filter.to_string())
        .map_err(|refusal| fault(refusal.cause()))
}

/// The list as it is stored: written back by the kit, so `cesql` reads `sql`.
pub fn normalised(filters: Vec<Filter>) -> Value {
    serde_json::from_str(&Filters::new(filters).to_string()).unwrap_or(Value::Null)
}

/// A stored list; `None` when it no longer parses, and then nothing matches.
pub fn stored(list: &Value) -> Option<Filters> {
    Filters::parse_with(&Limits::DEFAULT, &list.to_string()).ok()
}

/// Whether a subscription with `filters` gets `event`.
pub fn matches(filters: Option<&Filters>, event: &StoredEvent) -> bool {
    filters.is_some_and(|filters| !filters.is_empty() && filters.matches(&event.cloudevent(false)))
}

fn fault(cause: &Refusal) -> FilterFault {
    match cause {
        Refusal::UnsupportedDialect { .. } => FilterFault::Dialect,
        Refusal::InvalidExpression { position, .. } => FilterFault::Expression(*position),
        Refusal::TooLarge { .. } => FilterFault::TooLarge,
        Refusal::InvalidFilter { problem } => match problem {
            FilterProblem::NoEntries | FilterProblem::EmptyComposite => FilterFault::Empty,
            FilterProblem::EmptyValue | FilterProblem::AttributeName => FilterFault::Value,
            _ => FilterFault::Shape,
        },
        _ => FilterFault::Shape,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_kind_of_fault_is_named() {
        for (filter, expected) in [
            (json!("x"), FilterFault::Shape),
            (json!({}), FilterFault::Shape),
            (
                json!({ "exact": { "type": "a" }, "prefix": { "type": "b" } }),
                FilterFault::Shape,
            ),
            (json!({ "glob": { "type": "de.*" } }), FilterFault::Dialect),
            (json!({ "any": [] }), FilterFault::Empty),
            (json!({ "all": [] }), FilterFault::Empty),
            (json!({ "exact": {} }), FilterFault::Empty),
            (
                json!({ "any": [{ "exact": { "type": "" } }] }),
                FilterFault::Value,
            ),
            (json!({ "exact": { "type": "" } }), FilterFault::Value),
            (
                json!({ "exact": { "data.reason": "x" } }),
                FilterFault::Value,
            ),
            (json!({ "sql": "type = " }), FilterFault::Expression(7)),
            (json!({ "sql": "NOSUCH(type)" }), FilterFault::Expression(0)),
        ] {
            assert_eq!(parse(&filter), Err(expected), "{filter}");
        }
        let mut deep = json!({ "exact": { "type": "x" } });
        for _ in 0..40 {
            deep = json!({ "not": deep });
        }
        assert_eq!(parse(&deep), Err(FilterFault::TooLarge));
    }

    #[test]
    fn a_list_is_stored_as_the_kit_writes_it() {
        let filters = [
            json!({ "prefix": { "type": format!("{}job.", fieldlink_events::PREFIX) } }),
            json!({ "cesql": "subject LIKE 'PM-%'" }),
        ];
        let parsed = filters.iter().map(|f| parse(f).unwrap()).collect();
        let stored_list = normalised(parsed);
        assert_eq!(stored_list[1], json!({ "sql": "subject LIKE 'PM-%'" }));
        assert_eq!(stored(&stored_list).map(|f| f.len()), Some(2));
        assert!(!matches(None, &event()));
        assert!(!matches(stored(&json!([])).as_ref(), &event()));
    }

    fn event() -> StoredEvent {
        let kind = crate::kinds::JOB_CREATED;
        StoredEvent {
            id: uuid::Uuid::nil(),
            seq: 1,
            source: "urn:fieldlink:fieldlinkd:tenant:t".to_owned(),
            kind: kind.as_str().to_owned(),
            dataschema: kind.dataschema().to_owned(),
            classification: kind.classification(),
            personal: kind.personal_data(),
            subject: "PM-1".to_owned(),
            time: time::macros::datetime!(2026-12-07 10:00 UTC),
            job_id: None,
            job_seq: None,
            data: json!({ "reason": "Umzug" }),
            correlation: uuid::Uuid::nil(),
            causation: None,
            authtype: "system".to_owned(),
            authid: None,
        }
    }

    #[test]
    fn filters_see_attributes_never_data() {
        let event = event();
        let by_subject = stored(&json!([{ "sql": "subject = 'PM-1'" }]));
        assert!(matches(by_subject.as_ref(), &event));
        let by_data = stored(&json!([{ "sql": "reason = 'Umzug'" }]));
        assert!(!matches(by_data.as_ref(), &event));
        let by_schema = stored(&json!([{ "exact": { "dataschema": kind_schema() } }]));
        assert!(matches(by_schema.as_ref(), &event));
    }

    fn kind_schema() -> &'static str {
        crate::kinds::JOB_CREATED.dataschema()
    }
}
