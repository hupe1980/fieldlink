//! The sample road's record: the facts of a job of the Musterstadt example after it was
//! submitted, accepted by lapse and sealed. The docs site's sample bundle, the
//! verifier's fixtures and the tests are made from it, so they agree byte for byte.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::bundle::BundleFiles;
use crate::date::Date;
use crate::keys::{self, Signing};
use crate::money::Cents;
use crate::record::{
    Acceptance, Coded, JobRecord, Mark, Notice, RecordInput, RecordJob, RecordVisit, ResultEntry,
    StatementRef, View, build,
};
use crate::settle::{LineState, MoneyLine};
use crate::week::Week;

/// The instant the sample bundle states.
pub const CREATED_AT: &str = "2026-12-18T09:00:00Z";
/// The deployment the sample bundle names.
pub const SOURCE: &str = "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt";
/// Markup a test puts into every text it can, to see it shown as text.
pub const MARKUP: &str = "<script>alert(1)</script><img src=x onerror=alert(2)>";

fn day(text: &str) -> Date {
    Date::parse(text)
        .unwrap_or_else(|_| Date::from_ymd(2026, 1, 1).unwrap_or_else(|| unreachable!()))
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{}", keys::hex(&Sha256::digest(bytes)))
}

/// The sample's facts with `photos` as the visit's photos, signed by `key`; with
/// `markup` its reference and labels hold [`MARKUP`].
#[allow(clippy::too_many_lines, reason = "the facts of one job, written out")]
pub fn road(photos: &[Vec<u8>], key: &Signing, markup: bool) -> (JobRecord, BundleFiles) {
    let text = |plain: &str| {
        if markup {
            format!("{plain} {MARKUP}")
        } else {
            plain.to_owned()
        }
    };
    let digests: Vec<String> = photos.iter().map(|photo| digest(photo)).collect();
    let mut captures = vec![
        json!({ "step": "old-meter", "step_label": "Alten Zähler ablesen", "capture": "old-serial",
                "label": text("Zählernummer scannen"), "kind": "scan",
                "scan": { "raw": "1ESY1160000001", "serial": "1ESY1160000001", "entered": "scanned", "expected": "1ESY1160000001" },
                "readings": null, "photo": null, "choice": null }),
        json!({ "step": "old-meter", "step_label": "Alten Zähler ablesen", "capture": "old-reading",
                "label": "Zählerstand", "kind": "reading", "scan": null,
                "readings": [{ "register": "1.8.0", "unit": "kWh", "value": "45210.5" }],
                "photo": null, "choice": null }),
    ];
    for (index, photo) in digests.iter().enumerate() {
        captures.push(json!({
            "step": "photos", "step_label": "Fotos", "capture": format!("photo-{}", index + 1),
            "label": format!("Foto {}", index + 1), "kind": "photo", "scan": null, "readings": null,
            "photo": { "digest": photo, "bytes": photos[index].len(), "width": 1600, "height": 1200,
                       "sharpness": 412, "threshold": 100, "sharp": true, "kept": null },
            "choice": null }));
    }
    let view = json!({
        "id": "0193f0a0-0000-7000-8000-000000000002", "attempt": 1, "state": "submitted",
        "started_at": "2026-11-19T07:00:00Z", "ended_at": "2026-11-19T07:42:00Z",
        "firm": "elektro-meier", "firm_name": text("Elektro Meier GmbH"),
        "person": { "id": "jonas-keller", "name": "Jonas Keller" },
        "outcome": null, "reason": null, "responsible": null, "note": null, "outcome_photo": null,
        "captures": captures, "eligibility": null,
    });
    let result = serde_json::to_vec(&json!({
        "shape": "device-change.v1", "reference": text("PM-4712"),
        "old": { "serial": "1ESY1160000001", "readings": [{ "register": "1.8.0", "value": "45210.5" }] },
        "photos": digests,
    }))
    .unwrap_or_default();
    let result_digest = digest(&result);
    let firm_eligible = json!({ "eligible": true, "reasons": [], "on": "2026-11-19" });
    let input = RecordInput {
        job: RecordJob {
            id: "0193f0a0-0000-7000-8000-000000000001".to_owned(),
            reference: text("PM-4712"),
            job_type: "zaehlerwechsel".to_owned(),
            job_type_label: text("Zählerwechsel Strom"),
            catalog_version: "sha256:5e8f6b0c2d7a4e1f9b3c8d2a6e4f1b7c9d3e5a2f8b6c4d1e7a9f3b5c2d8e6a4f".to_owned(),
            firm: "elektro-meier".to_owned(),
            firm_name: text("Elektro Meier GmbH"),
            state: Coded::new("settled", "Abgerechnet"),
        },
        as_of: CREATED_AT.to_owned(),
        today: day("2026-12-18"),
        visits: vec![RecordVisit {
            visit_id: "0193f0a0-0000-7000-8000-000000000002".to_owned(),
            attempt: 1,
            day: day("2026-11-19"),
            state: "submitted".to_owned(),
            firm_name: text("Elektro Meier GmbH"),
            person_name: Some("Jonas Keller".to_owned()),
            eligibility: Some(json!({ "firm": firm_eligible, "person": firm_eligible })),
            nachweise: vec![
                json!({ "subject": "firm", "kind": "handwerksrolle", "label": "Eintrag in die Handwerksrolle",
                        "holder": "Elektro Meier GmbH", "scope": "elektrotechniker", "valid_from": null,
                        "valid_until": null, "rule": "DE-HwO-1-1" }),
                json!({ "subject": "firm", "kind": "installateurverzeichnis", "label": "Eintrag im Installateurverzeichnis",
                        "holder": "Elektro Meier GmbH", "scope": null, "valid_from": null,
                        "valid_until": "2027-12-31", "rule": "DE-NAV-13-2" }),
                json!({ "subject": "person", "kind": "elektrofachkraft", "label": "Elektrofachkraft",
                        "holder": "Jonas Keller", "scope": "niederspannung", "valid_from": null,
                        "valid_until": null, "rule": "DE-DGUV-V3-3" }),
            ],
            view,
            outcome_label: None,
        }],
        notices: vec![Notice {
            id: "0193f0a0-0000-7000-8000-000000000003".to_owned(),
            visit_id: "0193f0a0-0000-7000-8000-000000000002".to_owned(),
            submitted_at: "2026-11-19T07:42:00Z".to_owned(),
            accept_by: day("2026-12-03"),
            firm: "elektro-meier".to_owned(),
            firm_name: text("Elektro Meier GmbH"),
            sentence: crate::accept::notice_sentence(&text("Elektro Meier GmbH"), &text("PM-4712"), day("2026-12-03")),
        }],
        acceptance: Some(Acceptance {
            accepted_on: day("2026-12-03"),
            how: Coded::new("lapsed", "Frist abgelaufen"),
            reserved: Vec::new(),
            by: "pass".to_owned(),
            recorded_at: "2026-12-03T23:05:00Z".to_owned(),
        }),
        objections: Vec::new(),
        results: vec![ResultEntry {
            shape: "device-change.v1".to_owned(),
            digest: result_digest.clone(),
            href: "/api/v1/jobs/0193f0a0-0000-7000-8000-000000000001/results/0193f0a0-0000-7000-8000-000000000002".to_owned(),
            created_at: "2026-11-19T07:42:00Z".to_owned(),
            visit_id: "0193f0a0-0000-7000-8000-000000000002".to_owned(),
        }],
        marks: vec![Mark {
            kind: "sample".to_owned(),
            label: "Stichprobe".to_owned(),
            detail: None,
            seen: true,
        }],
        lines: vec![MoneyLine {
            key: "job:0193f0a0-0000-7000-8000-000000000001:accepted".to_owned(),
            kind: "accepted",
            item: "done".to_owned(),
            item_label: "Erledigt".to_owned(),
            amount: Cents::new(3850).unwrap_or_default(),
            state: LineState::Sealed,
            state_label: LineState::Sealed.label(),
            sentence: crate::explain::line_sealed(
                Cents::new(3850).unwrap_or_default(),
                Week::of(day("2026-12-03")),
                day("2026-12-11"),
                day("2026-12-25"),
                None,
            ),
            accept_by: None,
            accepted_on: Some(day("2026-12-03")),
            week: Week::of(day("2026-12-03")),
            statement_id: Some("elektro-meier-2026-w49".to_owned()),
            seal_on: day("2026-12-11"),
            due_on: day("2026-12-25"),
            paid_on: None,
        }],
        statement: Some(StatementRef {
            id: "elektro-meier-2026-w49".to_owned(),
            week: Week::of(day("2026-12-03")),
            state: Coded::new("sealed", "abgeschlossen"),
            sealed_at: Some("2026-12-10T23:05:00Z".to_owned()),
            digest: Some(digest(b"elektro-meier-2026-w49")),
            kid: Some(key.kid().to_owned()),
            due_on: day("2026-12-25"),
            paid_on: None,
        }),
        kid: key.kid().to_owned(),
        development: key.is_development(),
    };
    let record = build(&input, View::Bundle);
    let files = BundleFiles {
        results: vec![(result_digest, result)],
        photos: digests.into_iter().zip(photos.iter().cloned()).collect(),
        line: line_file(&record),
    };
    (record, files)
}

/// `statement-line.json` of a record whose line is sealed.
fn line_file(record: &JobRecord) -> Value {
    let lines: Vec<Value> = record
        .owed
        .lines
        .iter()
        .map(|line| {
            json!({ "key": line.key, "item": line.item, "amount_cents": line.amount.get(),
                    "state": line.state.as_str(), "statement_id": line.statement_id })
        })
        .collect();
    let statement = record.owed.statement.as_ref().map(|statement| {
        json!({ "id": statement.id, "digest": statement.digest, "signature": null,
                "kid": statement.kid, "development": record.development })
    });
    json!({ "lines": lines, "statement": statement })
}

/// The sample bundle, signed by `key` at [`CREATED_AT`].
pub fn bundle(photos: &[Vec<u8>], key: &Signing, markup: bool) -> Vec<u8> {
    let (record, files) = road(photos, key, markup);
    crate::bundle::write(&record, files, key, CREATED_AT, SOURCE).unwrap_or_default()
}
