//! „Darf er?": may this firm, and this person, do this job on this day.

use serde::{Serialize, Serializer};

use crate::catalog::{Catalog, NachweisKind, Requirement, Subject, Version};
use crate::date::Date;
use crate::explain::{self, Refusal};
use crate::ids::Id;
use crate::nachweis::{Holder, Nachweis};

/// Why a requirement is not met.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EligibilityCode {
    /// No record of the kind.
    Missing,
    /// A record in date that nobody has reviewed.
    NotReviewed,
    /// The record's first valid day lies ahead.
    NotYetValid,
    /// The record's last valid day has passed.
    Expired,
    /// A reviewed record in date that lacks the required scope.
    OutOfScope,
}

impl EligibilityCode {
    /// Every reason.
    pub const ALL: [Self; 5] = [
        Self::Missing,
        Self::NotReviewed,
        Self::NotYetValid,
        Self::Expired,
        Self::OutOfScope,
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "nachweis-missing",
            Self::NotReviewed => "nachweis-not-reviewed",
            Self::NotYetValid => "nachweis-not-yet-valid",
            Self::Expired => "nachweis-expired",
            Self::OutOfScope => "nachweis-out-of-scope",
        }
    }
}

impl Serialize for EligibilityCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One unmet requirement. It names kind, scope and dates, never a number or an issuer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EligibilityReason {
    /// The stable code.
    pub code: EligibilityCode,
    /// Whose requirement it is.
    pub subject: Subject,
    /// The required Nachweis kind.
    pub nachweis: Id,
    /// The scope the job type requires of it.
    pub scope: Option<Id>,
    /// The last valid day of an expired record.
    pub until: Option<Date>,
    /// The first day on which waiting cures the reason.
    pub from: Option<Date>,
    /// The German sentence.
    pub sentence: String,
}

impl EligibilityReason {
    /// The short form golden tests state: `<subject>/<nachweis>: <code>`.
    pub fn short(&self) -> String {
        format!(
            "{}/{}: {}",
            self.subject.as_str(),
            self.nachweis,
            self.code.as_str()
        )
    }
}

/// The answer to „Darf er?".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Eligibility {
    /// The catalogue version the answer was decided under.
    pub catalog: Version,
    /// The job type.
    pub job: Id,
    /// The day asked about.
    pub on: Date,
    /// Whether the work is allowed.
    pub eligible: bool,
    /// The unmet requirements, firm before person, in the job type's order.
    pub reasons: Vec<EligibilityReason>,
    /// The earliest day on which every reason is cured, if waiting alone cures all.
    pub from: Option<Date>,
}

/// What stands between a record and a requirement, ordered by what cures it soonest:
/// time, a reviewer, a renewal, another document. A record's standing is its gravest
/// fault; among several records the lightest standing decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    Satisfies,
    NotYetValid(Date),
    NotReviewed,
    /// Later ends are closer, so the order of the day is reversed.
    Expired(std::cmp::Reverse<Date>),
    OutOfScope,
}

fn standing(record: &Nachweis, scope: Option<&Id>, on: Date) -> Standing {
    // Gravest first: waiting is promised only for a record that needs nothing else.
    if scope.is_some_and(|scope| !record.scopes.contains(scope)) {
        Standing::OutOfScope
    } else if let Some(until) = record.valid_until.filter(|until| *until < on) {
        Standing::Expired(std::cmp::Reverse(until))
    } else if record.review.is_none() {
        Standing::NotReviewed
    } else if on < record.valid_from {
        Standing::NotYetValid(record.valid_from)
    } else {
        Standing::Satisfies
    }
}

fn reason(
    kind: &NachweisKind,
    subject: Subject,
    requirement: &Requirement,
    holder: &Holder,
    on: Date,
) -> Option<EligibilityReason> {
    let scope = requirement.scope.as_ref();
    let best = holder
        .nachweise
        .iter()
        .filter(|record| record.kind == requirement.nachweis)
        .map(|record| standing(record, scope, on))
        .min();
    let label = kind.label.as_str();
    let (code, until, from, sentence) = match best {
        Some(Standing::Satisfies) => return None,
        None => (
            EligibilityCode::Missing,
            None,
            None,
            explain::nachweis_missing(label),
        ),
        Some(Standing::OutOfScope) => (
            EligibilityCode::OutOfScope,
            None,
            None,
            explain::nachweis_out_of_scope(label, scope.map_or("", Id::as_str)),
        ),
        Some(Standing::NotReviewed) => (
            EligibilityCode::NotReviewed,
            None,
            None,
            explain::nachweis_not_reviewed(label),
        ),
        Some(Standing::NotYetValid(from)) => (
            EligibilityCode::NotYetValid,
            None,
            Some(from),
            explain::nachweis_not_yet_valid(label, from),
        ),
        Some(Standing::Expired(std::cmp::Reverse(until))) => (
            EligibilityCode::Expired,
            Some(until),
            None,
            explain::nachweis_expired(label, until),
        ),
    };
    Some(EligibilityReason {
        code,
        subject,
        nachweis: requirement.nachweis.clone(),
        scope: requirement.scope.clone(),
        until,
        from,
        sentence,
    })
}

/// Decides whether `firm`, and `person` if given, may do `job` on the day `on`.
///
/// Every unmet requirement yields one reason; when several records of a kind exist,
/// the one closest to meeting the requirement decides it. Records that are not
/// well-formed against the catalogue are refused, never skipped.
pub fn eligible(
    catalog: &Catalog,
    job: &Id,
    firm: &Holder,
    person: Option<&Holder>,
    on: Date,
) -> Result<Eligibility, Refusal> {
    let job_type = catalog
        .job(job)
        .ok_or_else(|| Refusal::unknown_job(job.as_str()))?;
    firm.validate(catalog, Subject::Firm)?;
    if let Some(person) = person {
        person.validate(catalog, Subject::Person)?;
    }
    let sides = [
        (Subject::Firm, Some(firm), &job_type.requires_firm),
        (Subject::Person, person, &job_type.requires_person),
    ];
    let mut reasons = Vec::new();
    for (subject, holder, requirements) in sides {
        let Some(holder) = holder else { continue };
        for requirement in requirements {
            // `compile` admits only requirements on declared kinds.
            let Some(kind) = catalog.nachweis_kinds().get(&requirement.nachweis) else {
                continue;
            };
            reasons.extend(reason(kind, subject, requirement, holder, on));
        }
    }
    let from = reasons
        .iter()
        .map(|r| r.from)
        .collect::<Option<Vec<Date>>>()
        .and_then(|days| days.into_iter().max());
    Ok(Eligibility {
        catalog: catalog.version().clone(),
        job: job.clone(),
        on,
        eligible: reasons.is_empty(),
        reasons,
        from,
    })
}
