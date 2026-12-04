//! What a job owes: its accepted-job item once, and its paid failed visits before the
//! first submission. Rework is the firm's Nacherfüllung and earns nothing.

use serde::{Deserialize, Serialize};

use crate::accept::How;
use crate::date::Date;
use crate::explain;
use crate::framework::FrameworkTerms;
use crate::ids::Id;
use crate::visit::Party;

/// Which price item a job type's accepted job and paid failed visit earn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceRoles {
    /// The item an accepted job earns.
    pub accepted: Id,
    /// The item a paid failed visit earns; without one no failed visit is paid.
    pub failed_visit: Option<Id>,
}

/// Why an item is owed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Cause {
    /// The job was accepted on a day.
    Accepted {
        /// The acceptance date.
        on: Date,
    },
    /// A visit failed on a day, for which a party is responsible.
    FailedVisit {
        /// Which visit of the job, from 1.
        attempt: u32,
        /// The day it ended.
        on: Date,
        /// Who is responsible.
        party: Party,
    },
}

impl Cause {
    /// The day that places the item in its week.
    pub fn on(&self) -> Date {
        match self {
            Self::Accepted { on } | Self::FailedVisit { on, .. } => *on,
        }
    }

    /// `accepted` or `failed-visit`.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Accepted { .. } => "accepted",
            Self::FailedVisit { .. } => "failed-visit",
        }
    }

    /// „Abgenommen am 08.12.2026." or „Besuch 1 am 24.11.2026 gescheitert, verantwortlich:
    /// Kunde."
    pub fn sentence(&self) -> String {
        match self {
            Self::Accepted { on } => explain::cause_accepted(*on),
            Self::FailedVisit { attempt, on, party } => {
                explain::cause_failed_visit(*attempt, *on, *party)
            }
        }
    }
}

/// One thing a firm is owed, before it is priced on a statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwedItem {
    /// `job:{job_id}:accepted` or `visit:{visit_id}:failed-visit`: an item is on one line
    /// ever.
    pub key: String,
    /// The job.
    pub job_id: String,
    /// The visit of a failed-visit item.
    pub visit_id: Option<String>,
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: Id,
    /// The job type's German name.
    pub job_type_label: String,
    /// The price item.
    pub item: Id,
    /// Why it is owed.
    pub cause: Cause,
    /// The framework version the job was called off under.
    pub framework_version: String,
    /// The catalogue version of the job.
    pub catalog_version: String,
}

impl OwedItem {
    /// The day of its cause.
    pub fn date(&self) -> Date {
        self.cause.on()
    }
}

/// A failed visit of a job, as the money needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedVisit {
    /// The visit.
    pub visit_id: String,
    /// Which visit of the job, from 1.
    pub attempt: u32,
    /// The day it ended, in Berlin.
    pub on: Date,
    /// Who is responsible.
    pub party: Party,
    /// Whether it ended before the job's first submission; a rework visit did not.
    pub before_first_submission: bool,
}

/// What the service knows of a job's money.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobMoneyFacts {
    /// The job.
    pub job_id: String,
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: Id,
    /// The job type's German name.
    pub job_type_label: String,
    /// The framework version of the job's package.
    pub framework_version: String,
    /// The job's catalogue version.
    pub catalog_version: String,
    /// The acceptance date of the current notice, while the job is submitted.
    pub accept_by: Option<Date>,
    /// The acceptance date, once accepted.
    pub accepted_on: Option<Date>,
    /// How it was accepted.
    pub how: Option<How>,
    /// The failed visits, in order.
    pub failed_visits: Vec<FailedVisit>,
}

impl JobMoneyFacts {
    /// The key of the accepted-job item.
    pub fn accepted_key(&self) -> String {
        format!("job:{}:accepted", self.job_id)
    }

    fn item(&self, key: String, visit_id: Option<String>, item: Id, cause: Cause) -> OwedItem {
        OwedItem {
            key,
            job_id: self.job_id.clone(),
            visit_id,
            reference: self.reference.clone(),
            job_type: self.job_type.clone(),
            job_type_label: self.job_type_label.clone(),
            item,
            cause,
            framework_version: self.framework_version.clone(),
            catalog_version: self.catalog_version.clone(),
        }
    }

    /// The item of `visit` if it is paid: its party listed, before the first
    /// submission, and the job type naming a failed-visit item.
    pub fn failed_item(
        &self,
        visit: &FailedVisit,
        roles: &PriceRoles,
        terms: &FrameworkTerms,
    ) -> Option<OwedItem> {
        let item = roles.failed_visit.as_ref()?;
        (visit.before_first_submission && terms.paid_failed_visits.contains(&visit.party)).then(
            || {
                self.item(
                    format!("visit:{}:failed-visit", visit.visit_id),
                    Some(visit.visit_id.clone()),
                    item.clone(),
                    Cause::FailedVisit {
                        attempt: visit.attempt,
                        on: visit.on,
                        party: visit.party,
                    },
                )
            },
        )
    }

    /// The accepted-job item, with `on` as its day.
    pub fn accepted_item(&self, roles: &PriceRoles, on: Date) -> OwedItem {
        self.item(
            self.accepted_key(),
            None,
            roles.accepted.clone(),
            Cause::Accepted { on },
        )
    }
}

/// Every item `facts` owes under `terms`: the paid failed visits in order, then the
/// accepted job.
pub fn of_job(facts: &JobMoneyFacts, roles: &PriceRoles, terms: &FrameworkTerms) -> Vec<OwedItem> {
    let mut items: Vec<OwedItem> = facts
        .failed_visits
        .iter()
        .filter_map(|visit| facts.failed_item(visit, roles, terms))
        .collect();
    if let Some(on) = facts.accepted_on {
        items.push(facts.accepted_item(roles, on));
    }
    items
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use crate::framework::Price;

    pub(crate) fn id(text: &str) -> Id {
        Id::parse(text).unwrap()
    }

    pub(crate) fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    pub(crate) fn roles() -> PriceRoles {
        PriceRoles {
            accepted: id("done"),
            failed_visit: Some(id("wasted-trip")),
        }
    }

    pub(crate) fn terms(version: &str) -> FrameworkTerms {
        let mut items = BTreeMap::new();
        items.insert(id("done"), Price::parse("38.50").unwrap());
        items.insert(id("wasted-trip"), Price::parse("12.00").unwrap());
        let mut prices = BTreeMap::new();
        prices.insert(id("zaehlerwechsel"), items);
        FrameworkTerms {
            version: version.to_owned(),
            firm: id("elektro-meier"),
            prices,
            paid_failed_visits: vec![Party::Customer, Party::Client],
            acceptance_working_days: 10,
            review_working_days: 4,
            payment_days: 14,
            sample_percent: 5,
        }
    }

    pub(crate) fn facts(job: &str) -> JobMoneyFacts {
        JobMoneyFacts {
            job_id: job.to_owned(),
            reference: format!("PM-{job}"),
            job_type: id("zaehlerwechsel"),
            job_type_label: "Zählerwechsel Strom".to_owned(),
            framework_version: "sha256:f1".to_owned(),
            catalog_version: "sha256:c1".to_owned(),
            accept_by: None,
            accepted_on: None,
            how: None,
            failed_visits: Vec::new(),
        }
    }

    fn failed(visit: &str, attempt: u32, party: Party, before: bool) -> FailedVisit {
        FailedVisit {
            visit_id: visit.to_owned(),
            attempt,
            on: day("2026-11-24"),
            party,
            before_first_submission: before,
        }
    }

    #[test]
    fn an_accepted_job_owes_its_item_once() {
        let mut job = facts("a");
        assert!(of_job(&job, &roles(), &terms("v")).is_empty());
        job.accepted_on = Some(day("2026-12-08"));
        let items = of_job(&job, &roles(), &terms("v"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "job:a:accepted");
        assert_eq!(items[0].item, id("done"));
        assert_eq!(items[0].cause.sentence(), "Abgenommen am 08.12.2026.");
    }

    #[test]
    fn only_listed_parties_before_the_first_submission_are_paid() {
        let mut job = facts("b");
        job.failed_visits = vec![
            failed("v1", 1, Party::Customer, true),
            failed("v2", 2, Party::Nobody, true),
            failed("v3", 3, Party::Client, false),
            failed("v4", 4, Party::Firm, true),
        ];
        let items = of_job(&job, &roles(), &terms("v"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "visit:v1:failed-visit");
        assert_eq!(items[0].item, id("wasted-trip"));
        assert_eq!(
            items[0].cause.sentence(),
            "Besuch 1 am 24.11.2026 gescheitert, verantwortlich: Kunde."
        );
        // Without a failed-visit role nothing is paid.
        let no_role = PriceRoles {
            accepted: id("done"),
            failed_visit: None,
        };
        assert!(of_job(&job, &no_role, &terms("v")).is_empty());
    }

    #[test]
    fn a_cause_travels_with_its_kind() {
        let cause = Cause::FailedVisit {
            attempt: 2,
            on: day("2026-11-24"),
            party: Party::Client,
        };
        let json = serde_json::to_string(&cause).unwrap();
        assert_eq!(
            json,
            "{\"kind\":\"failed-visit\",\"attempt\":2,\"on\":\"2026-11-24\",\"party\":\"client\"}"
        );
        assert_eq!(serde_json::from_str::<Cause>(&json).unwrap(), cause);
    }
}
