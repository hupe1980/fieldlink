//! The state of a work order as `work-request@1` says it, from the jobs that do its
//! lines. Every text is a code or a fixed label; a person's words, a name and an
//! address have no place here.

use std::collections::{BTreeMap, BTreeSet};

use fieldlink_core::{JobState, JobType, Outcome, OutcomeReason, ResultField};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::mapping::{self, Line, Medium};

/// The profile's name, as every document states it.
pub const PROFILE: &str = "work-request@1";
/// fieldlink's namespace in `extensions`.
pub const NAMESPACE: &str = "de.fieldlink";

/// What fieldlink knows of a line whose job has ended.
#[derive(Debug, Default)]
pub struct Ended {
    /// The newest result document; `None` once the household was erased.
    pub result: Option<Value>,
    /// The result as an event names it.
    pub named: Option<Value>,
    /// The day the work was done, `YYYY-MM-DD`.
    pub done_on: Option<String>,
    /// The instant the readings were taken.
    pub at: Option<String>,
    /// The chosen option of each choice, by capture.
    pub choices: BTreeMap<String, String>,
    /// How the last failed visit ended.
    pub failure: Option<(Outcome, Option<OutcomeReason>)>,
}

/// The profile's state of a line whose job is in `state`. Receivers book on
/// `completed` and never look back, so a submission that may still be returned is work
/// in progress.
pub const fn state_of(state: JobState) -> &'static str {
    match state {
        JobState::Created | JobState::Offered | JobState::Unplaced => "acknowledged",
        JobState::Placed | JobState::Submitted => "inProgress",
        JobState::Accepted | JobState::Settled => "completed",
        JobState::Failed => "failed",
        JobState::Cancelled => "cancelled",
    }
}

/// Whether a line or a work order in this state stays in it.
pub fn is_final(state: &str) -> bool {
    matches!(state, "completed" | "partial" | "failed" | "cancelled")
}

/// The state of the whole, from the states of its lines.
pub fn whole(lines: &[&str]) -> &'static str {
    let all = |state: &str| lines.iter().all(|line| *line == state);
    for state in ["acknowledged", "inProgress", "completed", "cancelled"] {
        if all(state) {
            return state;
        }
    }
    if lines.iter().any(|line| !is_final(line)) {
        "inProgress"
    } else if lines.contains(&"completed") {
        "partial"
    } else {
        "failed"
    }
}

/// The German label of a state.
pub fn label(state: &str) -> &'static str {
    match state {
        "acknowledged" => "Angenommen",
        "inProgress" => "In Arbeit",
        "completed" => "Erledigt",
        "partial" => "Teilweise erledigt",
        "failed" => "Nicht erledigt",
        "cancelled" => "Storniert",
        _ => "",
    }
}

/// The line as the document carries it.
pub fn line(
    id: &str,
    state: JobState,
    device: Option<&Value>,
    work: Option<(&Line, &JobType)>,
    ended: &Ended,
    photo: &dyn Fn(&str) -> String,
) -> Value {
    let state = state_of(state);
    let mut line = Map::new();
    line.insert("id".to_owned(), json!(id));
    line.insert("state".to_owned(), json!(state));
    match state {
        "completed" => {
            if let Some(day) = &ended.done_on {
                line.insert("done_on".to_owned(), json!(day));
            }
            if let Some((mapped, job_type)) = work {
                complete(&mut line, device, mapped, job_type, ended, photo);
            }
        }
        "failed" => {
            line.insert("reason".to_owned(), failed(ended.failure));
        }
        "cancelled" => {
            let reason = json!({ "code": "withdrawn", "text": label(state) });
            line.insert("reason".to_owned(), reason);
        }
        _ => {}
    }
    Value::Object(line)
}

fn failed(failure: Option<(Outcome, Option<OutcomeReason>)>) -> Value {
    let Some((outcome, reason)) = failure else {
        return json!({ "code": "other" });
    };
    let code = match (outcome, reason) {
        (Outcome::NoAccess | Outcome::NobodyHome, _) => "access.denied",
        (_, Some(OutcomeReason::WrongDevice)) => "device.mismatch",
        _ => "other",
    };
    let text = reason.map_or_else(|| outcome.label(), OutcomeReason::label);
    json!({ "code": code, "text": text })
}

fn complete(
    line: &mut Map<String, Value>,
    device: Option<&Value>,
    mapped: &Line,
    job_type: &JobType,
    ended: &Ended,
    photo: &dyn Fn(&str) -> String,
) {
    let concern = ended
        .choices
        .iter()
        .find_map(|(capture, option)| mapped.concerns.get(&format!("{capture}.{option}")));
    if let Some(code) = concern {
        line.insert("metrology_concern".to_owned(), json!({ "code": code }));
    }
    if mapped.kind != mapping::Kind::Exchange {
        return;
    }
    // The scan was compared with the requested device before the visit could end.
    let mut removed = device.cloned().unwrap_or_else(|| json!({}));
    let Some(result) = &ended.result else {
        line.insert("removed".to_owned(), removed);
        return;
    };
    let mut installed = installed(&result["new_device"]);
    for (found, part) in [(&mut removed, "old_device"), (&mut installed, "new_device")] {
        let readings = readings(
            &result[part]["readings"],
            mapped.medium,
            ended.at.as_deref(),
        );
        if !readings.is_empty() {
            found["readings"] = json!(readings);
        }
    }
    let option = result["seals"]["option"].as_str();
    if let (Some(option), Some(intact)) = (option, &mapped.intact) {
        let step = |field| job_type.filler(field).map(|(step, _)| &step.id);
        let on_new = step(ResultField::Seals) == step(ResultField::NewSerial);
        let found = if on_new { &mut installed } else { &mut removed };
        found["seals_intact"] = json!(option == intact.as_str());
    }
    line.insert("removed".to_owned(), removed);
    line.insert("installed".to_owned(), installed);
    let evidence: Vec<Value> = ["old_device", "new_device"]
        .into_iter()
        .filter_map(|part| result[part]["photo"]["digest"].as_str())
        .map(|digest| json!({ "kind": "plate-photo", "ref": photo(digest), "digest": digest }))
        .collect();
    if !evidence.is_empty() {
        line.insert("evidence".to_owned(), json!(evidence));
    }
}

/// Whether `text` is an identification number of DIN 43863-5.
fn is_identification(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 14
        && matches!(bytes[0], b'1' | b'4'..=b'9' | b'E' | b'F')
        && bytes[1..4].iter().all(u8::is_ascii_uppercase)
        && bytes[4..6]
            .iter()
            .all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
        && bytes[6..].iter().all(u8::is_ascii_digit)
}

/// The installed device, from its scan and what was copied from its plate. An
/// identification number carries the manufacturer and the serial.
fn installed(device: &Value) -> Value {
    let scanned = device["serial"].as_str().unwrap_or_default();
    let plate = &device["plate"];
    let number = plate["number"].as_str();
    let identification = [Some(scanned), number]
        .into_iter()
        .flatten()
        .find(|text| is_identification(text));
    let mut found = Map::new();
    let serial = match identification {
        Some(number) if number == scanned => &scanned[6..],
        _ => scanned,
    };
    found.insert("serial".to_owned(), json!(clipped(serial, 64)));
    if let Some(identification) = identification {
        found.insert("identification".to_owned(), json!(identification));
        found.insert("manufacturer".to_owned(), json!(&identification[1..4]));
    }
    if let Some(number) = number.filter(|number| Some(*number) != identification) {
        found.insert("number".to_owned(), json!(clipped(number, 64)));
    }
    if let Some(approval) = plate["approval"].as_str() {
        found.insert("approval".to_owned(), json!(clipped(approval, 64)));
    }
    let year = plate["marking_year"].as_str().and_then(|y| y.parse().ok());
    if let Some(year) = year.filter(|year: &u16| (1900..=2100).contains(year)) {
        found.insert("marking_year".to_owned(), json!(year));
    }
    Value::Object(found)
}

fn clipped(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

fn readings(list: &Value, medium: Medium, at: Option<&str>) -> Vec<Value> {
    let Some(at) = at else {
        return Vec::new();
    };
    let reading = |reading: &Value| {
        let obis = mapping::obis(reading["register"].as_str()?, medium)?;
        let value = canonical(reading["value"].as_str()?);
        Some(json!({ "obis": obis, "value": value, "unit": reading["unit"], "at": at }))
    };
    let list = list.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(reading).collect()
}

/// A typed reading without the leading zeros of its counter.
fn canonical(value: &str) -> &str {
    let whole = value.find('.').unwrap_or(value.len());
    let zeros = value[..whole.saturating_sub(1)]
        .bytes()
        .take_while(|b| *b == b'0')
        .count();
    &value[zeros..]
}

/// The document of the whole: `lines` in the order of the request, with the job and
/// the result of each, and the firms that are or were at work.
pub fn document(
    reference: &str,
    id: Uuid,
    lines: &[Value],
    detail: &[Value],
    firms: &BTreeSet<String>,
    at: &str,
) -> Value {
    let states: Vec<&str> = lines
        .iter()
        .filter_map(|line| line["state"].as_str())
        .collect();
    let state = whole(&states);
    let mut document = json!({
        "profile": PROFILE,
        "client_reference": reference,
        "work_order": { "id": id },
        "state": state,
        "lines": lines,
        "at": at,
        "extensions": { NAMESPACE: { "lines": detail } },
    });
    if matches!(state, "partial" | "failed" | "cancelled")
        && let Some(reason) = lines.iter().find_map(|line| line.get("reason"))
    {
        document["reason"] = reason.clone();
    }
    // One visit can be split between two firms; then no single one did the work.
    if let (1, Some(firm)) = (firms.len(), firms.first()) {
        document["firm"] = json!(firm);
    }
    document
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_follows_its_lines() {
        for (lines, state) in [
            (&["acknowledged", "acknowledged"][..], "acknowledged"),
            (&["acknowledged", "inProgress"], "inProgress"),
            (&["completed", "acknowledged"], "inProgress"),
            (&["failed", "inProgress"], "inProgress"),
            (&["completed", "completed"], "completed"),
            (&["completed", "cancelled"], "partial"),
            (&["completed", "failed"], "partial"),
            (&["failed", "cancelled"], "failed"),
            (&["cancelled", "cancelled"], "cancelled"),
        ] {
            assert_eq!(whole(lines), state, "{lines:?}");
            assert!(!label(state).is_empty());
        }
    }

    #[test]
    fn an_installed_device_is_named_by_what_its_plate_says() {
        let found = |device: Value| installed(&device);
        assert_eq!(
            found(json!({ "serial": "1ESY1160098765", "plate": {
                "number": "Z-9", "approval": "DE-16-MI003-PTB012", "marking_year": "2026" } })),
            json!({ "serial": "60098765", "identification": "1ESY1160098765",
                    "manufacturer": "ESY", "number": "Z-9",
                    "approval": "DE-16-MI003-PTB012", "marking_year": 2026 })
        );
        // The barcode holds the serial, the plate the identification number.
        assert_eq!(
            found(json!({ "serial": "60098765", "plate": { "number": "1ESY1160098765" } })),
            json!({ "serial": "60098765", "identification": "1ESY1160098765",
                    "manufacturer": "ESY" })
        );
        assert_eq!(
            found(json!({ "serial": "71998877", "plate": { "marking_year": "26" } })),
            json!({ "serial": "71998877" })
        );
        for no in [
            "2ESY1160098765",
            "1ESY11600987",
            "1esy1160098765",
            "1ESYG160098765",
        ] {
            assert!(!is_identification(no), "{no}");
        }
    }

    #[test]
    fn a_reading_loses_its_leading_zeros_and_nothing_else() {
        for (typed, value) in [
            ("045210.5", "45210.5"),
            ("0", "0"),
            ("000", "0"),
            ("000.50", "0.50"),
            ("10.0", "10.0"),
        ] {
            assert_eq!(canonical(typed), value);
        }
    }

    #[test]
    fn a_failure_has_a_code_and_a_fixed_label() {
        assert_eq!(
            failed(Some((Outcome::NobodyHome, None))),
            json!({ "code": "access.denied", "text": Outcome::NobodyHome.label() })
        );
        assert_eq!(
            failed(Some((Outcome::Finding, Some(OutcomeReason::WrongDevice))))["code"],
            "device.mismatch"
        );
        assert_eq!(
            failed(Some((Outcome::Finding, Some(OutcomeReason::Unsafe))))["code"],
            "other"
        );
    }
}
