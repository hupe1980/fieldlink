//! packages: jobs of one firm and one job type, summed up without anything that
//! identifies a customer.

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

use crate::date::Date;
use crate::explain;
use crate::framework::{Framework, Price};
use crate::ids::Id;
use crate::job::ValidJob;

/// A package's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PackageState {
    /// Formed from an arrival, not yet called off.
    Proposed,
    /// Called off to its firm, waiting for the answer.
    Offered,
    /// Taken by the firm.
    Taken,
    /// The firm cannot take it, or did not answer in time.
    Unplaced,
}

impl PackageState {
    /// Every state.
    pub const ALL: [Self; 4] = [Self::Proposed, Self::Offered, Self::Taken, Self::Unplaced];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Offered => "offered",
            Self::Taken => "taken",
            Self::Unplaced => "unplaced",
        }
    }

    /// The state of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::package_state(self)
    }
}

impl Serialize for PackageState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Why a firm does not take a package; the list is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeclineReason {
    /// The firm has no capacity.
    NoCapacity,
    /// The postcodes lie outside the firm's area.
    OutsideArea,
    /// The price does not fit.
    Price,
    /// Something else, said in a note.
    Other,
}

/// The code of the reason a package is unplaced for when its answer deadline passed;
/// its label is [`explain::no_answer`].
pub const NO_ANSWER: &str = "no-answer";

/// The code of the reason a package is unplaced for when its offer e-mail could not be
/// delivered; its label is [`explain::mail_not_sent`].
pub const MAIL_NOT_SENT: &str = "mail-not-sent";

impl DeclineReason {
    /// Every reason.
    pub const ALL: [Self; 4] = [
        Self::NoCapacity,
        Self::OutsideArea,
        Self::Price,
        Self::Other,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoCapacity => "no-capacity",
            Self::OutsideArea => "outside-area",
            Self::Price => "price",
            Self::Other => "other",
        }
    }

    /// The reason of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::decline_reason(self)
    }

    /// Whether the reason must come with a note.
    pub const fn needs_note(self) -> bool {
        matches!(self, Self::Other)
    }
}

impl Serialize for DeclineReason {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// How many jobs of a package lie in one street.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct StreetCount {
    /// The postcode.
    pub postcode: String,
    /// The street, without any house number.
    pub street: String,
    /// The number of jobs.
    pub count: usize,
}

/// One unit price of a package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PriceLine {
    /// The price item.
    pub item: Id,
    /// The German label, such as „je erledigtem Auftrag".
    pub label: String,
    /// The amount.
    pub amount: Price,
}

/// What a firm may know of a package before it takes it. The type has no place for a
/// house number, a customer's name, a serial, a reference or an asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageSummary {
    /// The firm.
    pub firm: Id,
    /// The job type.
    pub job_type: Id,
    /// The number of jobs.
    pub count: usize,
    /// The postcodes, each once, in order.
    pub postcodes: Vec<String>,
    /// The streets with their counts, by postcode and then by name.
    pub streets: Vec<StreetCount>,
    /// The earliest day a job may be done, if any job states one.
    pub not_before: Option<Date>,
    /// The last day a job is due.
    pub last_due: Date,
    /// The unit prices of the job type, ordered by item.
    pub prices: Vec<PriceLine>,
    /// When the firm is paid, in the framework's words.
    pub payment_term: String,
}

/// Sums up the jobs of one package for the firm of `framework`; the job type is the
/// first job's. No jobs give no summary.
pub fn summarise(jobs: &[ValidJob], framework: &Framework) -> Option<PackageSummary> {
    let first = jobs.first()?;
    let mut streets: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for site in jobs.iter().filter_map(|job| job.site.as_ref()) {
        let street = (site.postcode.as_str(), site.street.as_str());
        let count = streets.entry(street).or_default();
        *count = count.saturating_add(1);
    }
    let mut postcodes: Vec<String> = streets.keys().map(|(code, _)| (*code).to_owned()).collect();
    postcodes.dedup();
    let prices = framework.prices.get(&first.job_type);
    Some(PackageSummary {
        firm: framework.firm.clone(),
        job_type: first.job_type.clone(),
        count: jobs.len(),
        postcodes,
        streets: streets
            .into_iter()
            .map(|((postcode, street), count)| StreetCount {
                postcode: postcode.to_owned(),
                street: street.to_owned(),
                count,
            })
            .collect(),
        not_before: jobs.iter().filter_map(ValidJob::not_before_day).min(),
        last_due: jobs.iter().map(ValidJob::due_day).max()?,
        prices: prices
            .into_iter()
            .flatten()
            .map(|(item, amount)| PriceLine {
                item: item.clone(),
                label: explain::price_label(item.as_str()),
                amount: *amount,
            })
            .collect(),
        payment_term: framework.payment_term_sentence(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_and_reasons_have_their_wire_values_and_labels() {
        for state in PackageState::ALL {
            assert_eq!(PackageState::parse(state.as_str()), Some(state));
            assert!(!state.label().is_empty());
        }
        for reason in DeclineReason::ALL {
            assert_eq!(DeclineReason::parse(reason.as_str()), Some(reason));
            assert_eq!(reason.needs_note(), reason == DeclineReason::Other);
        }
        assert_eq!(DeclineReason::parse(NO_ANSWER), None);
        assert_eq!(DeclineReason::parse(MAIL_NOT_SENT), None);
        assert_eq!(DeclineReason::Other.label(), "Anderes");
        assert_eq!(
            serde_json::to_string(&DeclineReason::OutsideArea).unwrap(),
            "\"outside-area\""
        );
    }
}
