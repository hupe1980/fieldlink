//! A receiver uses the emitted event and the exact visit resource from a running service.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::{SYSTEM, Service, TOKEN, repo, run, service_with};

const REPAIR: &str = "examples/field-work/telco-repair.json";
const SAMPLES: &str = "examples/field-work/receiver-conformance";

fn get(service: &Service, path: &str) -> Value {
    let body = ureq::get(format!("{}{path}", service.url))
        .header("authorization", format!("Bearer {TOKEN}"))
        .call()
        .unwrap()
        .body_mut()
        .read_to_string()
        .unwrap();
    serde_json::from_str(&body).unwrap()
}

fn post(service: &Service, path: &str, token: &str, data: &Value) -> Value {
    let body = ureq::post(format!("{}{path}", service.url))
        .header("authorization", format!("Bearer {token}"))
        .header("origin", "https://fieldlink.test")
        .header("content-type", "application/json")
        .send(data.to_string())
        .unwrap()
        .body_mut()
        .read_to_string()
        .unwrap();
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&body).unwrap()
    }
}

fn write_json(dir: &Path, name: &str, value: &Value) {
    fs::write(dir.join(name), serde_json::to_vec(value).unwrap()).unwrap();
}

fn repair_visit(service: &Service, order: &Value) -> (String, String) {
    let imported = post(
        service,
        "/api/v1/jobs",
        TOKEN,
        &json!({"documents":[order]}),
    );
    assert_eq!(imported["summary"]["created"], 1);
    let package = imported["packages"][0]["id"].as_str().unwrap();
    post(
        service,
        &format!("/api/v1/packages/{package}/call-off"),
        TOKEN,
        &json!({}),
    );
    let mails = get(service, "/api/v1/dev/mail");
    let mail_id = mails["items"][0]["id"].as_str().unwrap();
    let mail = get(service, &format!("/api/v1/dev/mail/{mail_id}"));
    let key = mail["links"][0]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    post(
        service,
        &format!("/api/v1/offers/{key}/take"),
        TOKEN,
        &json!({}),
    );
    let job = get(service, "/api/v1/jobs?reference=W-001")["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let firm = get(service, "/api/v1/dev/session?role=firm");
    let firm = firm["token"].as_str().unwrap();
    let link = post(
        service,
        "/api/v1/firm/people/jonas-keller/link",
        firm,
        &json!({}),
    );
    let technician = link["url"].as_str().unwrap().split_once('#').unwrap().1;
    post(
        service,
        "/api/v1/firm/assignments",
        firm,
        &json!({"person":"jonas-keller", "day":"2026-11-19", "jobs":[job]}),
    );
    let visit = post(
        service,
        &format!("/api/v1/field/jobs/{job}/visit"),
        technician,
        &json!({}),
    );
    let visit = visit["id"].as_str().unwrap();
    post(
        service,
        &format!("/api/v1/field/visits/{visit}/submit"),
        technician,
        &json!({"captures":{
            "diagnosis":{"kind":"choice","option":"service-restored"},
            "test-id":{"kind":"text","value":"OPT-77"}
        }}),
    );
    (job, visit.to_owned())
}

#[test]
fn emitted_repair_event_and_visit_confirm_only_matching_ticket_evidence() {
    let Some(service) = service_with(true, "examples/field-work", "catalog/example-field-work")
    else {
        return;
    };
    let order: Value = serde_json::from_slice(&fs::read(repo().join(REPAIR)).unwrap()).unwrap();
    let (job, visit) = repair_visit(&service, &order);
    let events = get(&service, "/api/v1/events?limit=100");
    let event = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| {
            e["type"] == fieldlink_service::events::catalog::JOB_SUBMITTED
                && e["data"]["extensions"]["de.fieldlink"]["job_id"] == job
        })
        .unwrap();
    let own = &event["data"]["extensions"]["de.fieldlink"];
    let path = format!("/api/v1/jobs/{job}/results/{visit}");
    assert_eq!(
        own["result"]["href"],
        format!("https://fieldlink.test{path}")
    );
    let mut response = ureq::get(format!("{}{path}", service.url))
        .header("authorization", format!("Bearer {SYSTEM}"))
        .call()
        .unwrap();
    let receipt = response.body_mut().read_to_vec().unwrap();
    let digest = fieldlink_service::blobs::digest_of(&receipt);
    assert_eq!(response.headers()["etag"], format!("\"{digest}\""));
    assert_eq!(own["result"]["digest"], digest);

    let dir = std::env::temp_dir()
        .join(format!("{}-blobs", service.name))
        .join("receiver");
    fs::create_dir(&dir).unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(repo().join(SAMPLES).join("manifest.json")).unwrap())
            .unwrap();
    manifest["cases"] = json!([{
        "id":"case-001", "origin":"https://fieldlink.test", "source":event["source"], "job_id":job, "job":"order.json",
        "revisions":[{"ordinal":1, "visit_id":visit, "digest":digest, "mapping":"repair", "result":"result.json",
            "events":["event.json", "event.json"], "observations":["observed.json"]}],
        "expected":{"verdict":"applied", "applied":1, "deliveries":1, "replays":1}
    }]);
    let mut observed = json!({
        "scope":manifest["mappings"]["repair"]["scope"], "source":event["source"], "job_id":job,
        "visit_id":visit, "digest":digest, "record":"REF-TICKET-77", "status":"applied",
        "fields":{"work_order":"W-001", "resolution":"service-restored", "test_record":"OPT-77"}
    });
    write_json(&dir, "manifest.json", &manifest);
    write_json(&dir, "order.json", &order);
    write_json(&dir, "event.json", event);
    write_json(&dir, "observed.json", &observed);
    fs::write(dir.join("result.json"), receipt).unwrap();
    let check = || {
        let (code, out, err) = run(
            &[
                "posting",
                "check",
                dir.to_str().unwrap(),
                "--expect",
                "--json",
            ],
            &[],
        );
        assert!(err.is_empty(), "{err}");
        (code, serde_json::from_str::<Value>(&out).unwrap())
    };
    let (code, report) = check();
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["cases"][0]["applied"], 1);
    assert_eq!(report["cases"][0]["replays"], 1);
    observed["fields"]["test_record"] = json!("unrelated-ticket");
    write_json(&dir, "observed.json", &observed);
    let (code, report) = check();
    assert_eq!(code, 1, "{report}");
    assert_eq!(report["cases"][0]["verdict"], "field-mismatch");
    assert_eq!(report["cases"][0]["applied"], 0);
}
