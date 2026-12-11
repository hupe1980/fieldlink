//! Every event type fieldlinkd sends: the published catalogue's, and the ones whose
//! data is a role contract of the Open Utility Stack, declared here with its URN.

use fieldlink_events::{Classification, EventType, PersonalData};

pub use fieldlink_events::{
    JOB_ACCEPTED, JOB_CANCELLED, JOB_CREATED, JOB_FAILED, JOB_PLACED, JOB_RETURNED, JOB_UNPLACED,
    PACKAGE_OFFERED, PACKAGE_TAKEN, PACKAGE_UNPLACED, STATEMENT_PAID, STATEMENT_SEALED, TEST_PING,
};

/// The role contract a visit fact is published as.
pub const APPOINTMENT: &str = "urn:open-utility-stack:appointment:1";
/// The role contract of an erasure fieldlink receives.
pub const ERASURE: &str = "urn:open-utility-stack:erasure:1";
/// The definition of fieldlink's answer to an erasure.
pub const ERASURE_CONFIRMATION: &str = "urn:open-utility-stack:erasure:1:confirmation";

/// The role contract of work an asset register requests and hears of.
pub const WORK_REQUEST: &str = "urn:open-utility-stack:work-request:1";
/// The definition a request validates against.
pub const WORK_REQUEST_REQUEST: &str = "urn:open-utility-stack:work-request:1:request";

const HOUSEHOLD: Option<PersonalData> = Some(PersonalData::Standard);

const fn role(name: &'static str, contract: &'static str) -> EventType {
    EventType::declare(name, contract, Classification::Confidential, HOUSEHOLD)
}

/// A visit was submitted with complete evidence: `appointment@1` `completed`.
pub const JOB_SUBMITTED: EventType = role("de.fieldlink.job.submitted", APPOINTMENT);
/// A firm agreed the day of a visit with the customer: `appointment@1` `confirmed`.
pub const VISIT_SCHEDULED: EventType = role("de.fieldlink.visit.scheduled", APPOINTMENT);
/// A visit ended with an outcome instead of the work: `appointment@1` `failed`.
pub const VISIT_FAILED: EventType = role("de.fieldlink.visit.failed", APPOINTMENT);
/// An agreed day was called off: `appointment@1` `cancelled`.
pub const VISIT_CANCELLED: EventType = role("de.fieldlink.visit.cancelled", APPOINTMENT);
/// fieldlink's answer to an `erasure@1`.
pub const ERASURE_CONFIRMED: EventType =
    role("de.fieldlink.erasure.confirmed", ERASURE_CONFIRMATION);
/// A requested line changed its state: the whole work order as `work-request@1`.
pub const WORK_ORDER_CHANGED: EventType = role("de.fieldlink.work-order.changed", WORK_REQUEST);

/// The types this service declares beside the catalogue.
pub const DECLARED: [EventType; 6] = [
    JOB_SUBMITTED,
    VISIT_SCHEDULED,
    VISIT_FAILED,
    VISIT_CANCELLED,
    ERASURE_CONFIRMED,
    WORK_ORDER_CHANGED,
];

/// Every type fieldlinkd sends.
pub fn all() -> impl Iterator<Item = EventType> {
    fieldlink_events::all().iter().copied().chain(DECLARED)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use fieldlink_service::events::own_schema;
    use serde_json::Value;

    use super::*;

    #[test]
    fn every_type_has_its_schema_and_every_schema_its_type() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/events/v1");
        let mut files = BTreeSet::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let kind = name
                .strip_suffix(".json")
                .unwrap_or_else(|| panic!("{name} is no schema"));
            let schema: Value =
                serde_json::from_str(&std::fs::read_to_string(dir.join(&name)).unwrap()).unwrap();
            assert_eq!(
                schema["$schema"], "https://json-schema.org/draft/2020-12/schema",
                "{name}"
            );
            assert_eq!(schema["$id"], own_schema(kind), "{name}");
            // Closed: a field that is not stated cannot leave.
            assert_eq!(schema["additionalProperties"], false, "{name}");
            assert!(
                schema["description"]
                    .as_str()
                    .is_some_and(|text| text.len() > 20),
                "{name}"
            );
            files.insert(kind.to_owned());
        }
        let types: BTreeSet<String> = all().map(|kind| kind.as_str().to_owned()).collect();
        assert_eq!(files, types);
        assert_eq!(types.len(), 19);
    }

    #[test]
    fn everything_about_a_job_or_a_statement_is_a_households_data() {
        for kind in all() {
            let about_people = !kind.as_str().contains(".package.") && kind != TEST_PING;
            assert_eq!(kind.personal_data().is_some(), about_people, "{kind}");
            assert_eq!(
                fieldlink_events::find(kind.as_str()).is_some(),
                kind.is_own()
            );
        }
    }
}
