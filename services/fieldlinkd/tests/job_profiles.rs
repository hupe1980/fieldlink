//! Different field contracts share one deployment and each receipt survives rework.
mod common;

use axum::http::StatusCode;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use common::{Ctx, Options};
use fieldlink_core::{bundle, keys};
use fieldlink_service::blobs;
use serde_json::{Value, json};
use uuid::Uuid;

const FIELD_DAY: &str = "2026-11-19";
const MARKER: &str = "private-enrolment-example";
const FIRM: &str = "elektro-meier";

fn fixture(name: &str) -> Value {
    serde_json::from_slice(
        &std::fs::read(common::repo().join("examples/field-work").join(name)).unwrap(),
    )
    .unwrap()
}

async fn submit(ctx: &Ctx, key: &str, visit: Uuid, captures: Value) -> common::Answer {
    ctx.with(
        key,
        "POST",
        &format!("/api/v1/field/visits/{visit}/submit"),
        Some(json!({"captures": captures})),
    )
    .await
}

fn repair_capture(reference: &str) -> Value {
    json!({"diagnosis": {"kind":"choice","option":"service-restored"}, "test-id": {"kind":"text","value":reference}})
}

async fn check_receipt(
    ctx: &Ctx,
    job: Uuid,
    visit: Uuid,
    shape: &str,
    outcome: &str,
) -> common::Answer {
    let path = format!("/api/v1/jobs/{job}/results/{visit}");
    let receipt = ctx.with(common::SYSTEM, "GET", &path, None).await;
    assert_eq!(receipt.status, StatusCode::OK, "{}", receipt.text());
    let value = receipt.json();
    let digest = blobs::digest_of(&receipt.bytes);
    assert_eq!(value["shape"], shape);
    assert_eq!(value["outcome"], outcome);
    assert_eq!(value["job"]["id"], json!(job));
    assert!(ctx.state.result_schemas[shape].is_valid(&value));
    assert_eq!(receipt.headers["etag"], format!("\"{digest}\""));
    let pointer: Value = sqlx::query_scalar(
        "SELECT r FROM event,
                LATERAL COALESCE(data->'extensions'->'de.fieldlink'->'result', data->'result') AS r
         WHERE job_id = $1 AND r->>'digest' = $2",
    )
    .bind(job)
    .bind(&digest)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        pointer,
        json!({"shape":shape, "digest":digest, "href":format!("{}{path}", common::PUBLIC_URL)})
    );
    let archive = ctx
        .with(
            common::COORDINATOR,
            "GET",
            &format!("/api/v1/jobs/{job}/record/bundle"),
            None,
        )
        .await;
    assert_eq!(archive.status, StatusCode::OK, "{}", archive.text());
    assert!(bundle::verify(&archive.bytes, &keys::Keys::parse(ctx.state.signer.kid())).valid);
    let entries = bundle::unzip(&archive.bytes).unwrap();
    assert!(
        entries
            .iter()
            .any(|(path, bytes)| path.starts_with("results/") && bytes == &receipt.bytes)
    );
    assert!(entries.iter().all(|(_, bytes)| {
        !bytes
            .windows(MARKER.len())
            .any(|window| window == MARKER.as_bytes())
    }));
    receipt
}

async fn restart_with_new_catalog(ctx: Ctx) -> Ctx {
    let mut config = ctx.state.config.clone();
    let copy = config.blob_dir.join("catalog-revision");
    std::fs::create_dir_all(copy.join("jobs")).unwrap();
    std::fs::copy(
        config.catalog_dir.join("catalog.toml"),
        copy.join("catalog.toml"),
    )
    .unwrap();
    for file in std::fs::read_dir(config.catalog_dir.join("jobs")).unwrap() {
        let file = file.unwrap();
        let text = std::fs::read_to_string(file.path())
            .unwrap()
            .replace("Prüfreferenz", "Messprotokoll-Referenz")
            .replace(
                "Telekommunikationsstörung beheben",
                "Glasfaserverbindung prüfen",
            );
        std::fs::write(copy.join("jobs").join(file.file_name()), text).unwrap();
    }
    config.catalog_dir = copy;
    let loaded = fieldlinkd::load::load(&config.catalog_dir, &config.data_dir).unwrap();
    let state = fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
        .await
        .unwrap();
    assert_ne!(state.catalog.version(), ctx.state.catalog.version());
    Ctx {
        app: fieldlinkd::router(state.clone()),
        state,
        ..ctx
    }
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one deployment exercises the interleaved contracts"
)]
async fn mixed_jobs_pin_their_fields_and_replay_each_visit() {
    let options = Options {
        catalog_dir: common::repo().join("catalog/example-field-work"),
        data_dir: common::repo().join("examples/field-work"),
        ..Options::default()
    };
    let Some(ctx) = common::ctx_with(options).await else {
        return;
    };
    let mut meter = common::document("METER");
    meter.as_object_mut().unwrap().remove("not_before");
    let repair = fixture("telco-repair.json");
    let commissioning = fixture("hems-commissioning.json");
    let mut failed_repair = repair.clone();
    failed_repair["reference"] = json!("R-FAIL");
    let mut failed_commissioning = commissioning.clone();
    failed_commissioning["reference"] = json!("H-FAIL");
    let intake = ctx
        .post(
            "/api/v1/jobs",
            json!({"documents":[meter,repair,commissioning,failed_repair,failed_commissioning]}),
        )
        .await;
    for package in intake["packages"].as_array().unwrap() {
        ctx.take(package["id"].as_str().unwrap()).await;
    }
    let repair = ctx.job_of("W-001").await;
    let commissioning = ctx.job_of("W-002").await;
    let meter = ctx.job_of("METER").await;
    let rf = ctx.job_of("R-FAIL").await;
    let hf = ctx.job_of("H-FAIL").await;
    let (key, monteur, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    ctx.assign(monteur, &[meter, repair, commissioning, rf, hf], FIELD_DAY)
        .await;
    let r = ctx.start(&key, repair).await;
    let h = ctx.start(&key, commissioning).await;
    let original_version = ctx.state.catalog.version().as_str().to_owned();
    let ctx = restart_with_new_catalog(ctx).await;
    assert_eq!(
        ctx.get(&format!("/api/v1/jobs/{repair}")).await["job_type_name"],
        "Telekommunikationsstörung beheben"
    );
    let invalid = submit(
        &ctx,
        &key,
        h,
        json!({"device-record":{"kind":"opaque","value":STANDARD.encode(MARKER)}}),
    )
    .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(ctx.count("result").await, 0);
    let repair_body = repair_capture("OPT-77");
    let accepted = submit(&ctx, &key, r, repair_body.clone()).await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    let lines = accepted.json()["summary"]["lines"].clone();
    assert_eq!(
        lines,
        json!([
            {"label":"Prüfergebnis","value":"Anschluss wiederhergestellt"},
            {"label":"Prüfreferenz","value":"OPT-77"}
        ]),
        "a repair says what was repaired, not what a meter exchange sends"
    );
    assert_eq!(
        submit(&ctx, &key, r, repair_body).await.status,
        StatusCode::OK
    );
    let record = include_bytes!("../../../catalog/example-field-work/fixtures/device-record.bin");
    let accepted = submit(
        &ctx,
        &key,
        h,
        json!({"device-record":{"kind":"opaque","value":STANDARD.encode(record)}}),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    let m = ctx.submit(&key, meter).await;
    check_receipt(&ctx, meter, m, "device-change.v1", "done").await;
    let first = check_receipt(&ctx, repair, r, "repair.v1", "done").await;
    assert_eq!(first.json()["data"]["test_reference"], "OPT-77");
    let device = check_receipt(&ctx, commissioning, h, "commissioning.v1", "done")
        .await
        .json();
    assert_eq!(device["job"]["catalog_version"], original_version);
    assert_eq!(device["data"]["record_sha256"], blobs::digest_of(record));
    let bytes = STANDARD
        .decode(device["data"]["record_b64"].as_str().unwrap())
        .unwrap();
    assert_eq!(&bytes, record);
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    let public: Value = serde_json::from_str(include_str!(
        "../../../catalog/example-field-work/fixtures/device-key.json"
    ))
    .unwrap();
    let public = STANDARD
        .decode(public["public_key_b64"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let sig = STANDARD
        .decode(envelope["signature_b64"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    assert!(keys::verify(
        &public,
        &STANDARD
            .decode(envelope["payload_b64"].as_str().unwrap())
            .unwrap(),
        &sig
    ));
    assert_ne!(
        ctx.with(
            &key,
            "GET",
            &format!("/api/v1/jobs/{commissioning}/results/{h}"),
            None
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        ctx.with(
            common::SYSTEM,
            "GET",
            &format!("/api/v1/jobs/{repair}/results/{h}"),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    ctx.post(
        &format!("/api/v1/jobs/{repair}/acceptance"),
        json!({"decision":"object","defects":["other"],"note":"Messung wiederholen."}),
    )
    .await;
    ctx.assign(monteur, &[repair], FIELD_DAY).await;
    let rework = ctx.start(&key, repair).await;
    assert_eq!(
        submit(&ctx, &key, rework, repair_capture("OPT-78"))
            .await
            .status,
        StatusCode::OK
    );
    assert_ne!(
        check_receipt(&ctx, repair, rework, "repair.v1", "done")
            .await
            .bytes,
        first.bytes
    );
    assert_eq!(
        check_receipt(&ctx, repair, r, "repair.v1", "done")
            .await
            .bytes,
        first.bytes
    );
    for (job, shape) in [(rf, "repair.v1"), (hf, "commissioning.v1")] {
        let visit = ctx.start(&key, job).await;
        let path = format!("/api/v1/field/visits/{visit}/outcome");
        let invalid = ctx
            .with(
                &key,
                "POST",
                &path,
                Some(json!({"outcome":"nobody-home","reason":null,"note":null,"photo":null})),
            )
            .await;
        assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
        let ended=ctx.with(&key,"POST",&path,Some(json!({"outcome":"aborted","reason":"material-missing","note":null,"photo":null}))).await;
        assert_eq!(ended.status, StatusCode::OK, "{}", ended.text());
        let failed = check_receipt(&ctx, job, visit, shape, "failed")
            .await
            .json();
        assert_eq!(failed["visit"]["id"], json!(visit));
        assert_eq!(failed["data"]["responsible"], "firm");
    }
    ctx.close().await;
}

#[tokio::test]
async fn an_existing_shape_cannot_be_republished_with_a_different_schema() {
    let Some(ctx) = common::ctx().await else {
        return;
    };
    sqlx::query("INSERT INTO result_contract (shape, schema_text) VALUES ('repair.v1', '{}')")
        .execute(&ctx.pool)
        .await
        .unwrap();
    let mixed = fieldlinkd::load::load(
        &common::repo().join("catalog/example-field-work"),
        &common::repo().join("examples/field-work"),
    )
    .unwrap();
    let refused = fieldlinkd::state::store_catalog(
        &ctx.pool,
        &ctx.state.clock,
        &mixed.catalog,
        &mixed.catalog_sources,
    )
    .await
    .unwrap_err();
    assert!(refused.0.contains("repair.v1 is already bound"));
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM result_contract WHERE shape = 'commissioning.v1'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    assert_eq!(ctx.count("catalog_version").await, 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_catalogue_authored_inspection_releases_only_selected_observations() {
    let Some(ctx) = common::ctx_with(Options {
        catalog_dir: common::repo().join("catalog/example-field-work"),
        data_dir: common::repo().join("examples/field-work"),
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let intake = ctx
        .post(
            "/api/v1/jobs",
            json!({"documents":[fixture("site-inspection.json")]}),
        )
        .await;
    ctx.take(intake["packages"][0]["id"].as_str().unwrap())
        .await;
    let job = ctx.job_of("I-001").await;
    let (key, monteur, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    ctx.assign(monteur, &[job], FIELD_DAY).await;
    let visit = ctx.start(&key, job).await;
    let captures = json!({
        "condition": {"kind":"choice", "option":"needs-repair"},
        "inspection-reference": {"kind":"text", "value":"REPORT-25"},
        "internal-reference": {"kind":"text", "value":MARKER}
    });
    let ended = submit(&ctx, &key, visit, captures).await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.text());
    assert_eq!(
        ended.json()["summary"]["lines"],
        json!([
            {"label":"Zustand","value":"Reparatur erforderlich"},
            {"label":"Begehungsreferenz","value":"REPORT-25"}
        ])
    );
    let receipt = check_receipt(&ctx, job, visit, "work-report.v1", "done")
        .await
        .json();
    assert_eq!(
        receipt["data"]["observations"],
        json!([
            {"capture":"condition","kind":"choice","value":"needs-repair"},
            {"capture":"inspection-reference","kind":"text","value":"REPORT-25"}
        ])
    );
    let stored: Value = sqlx::query_scalar("SELECT captures FROM visit WHERE id = $1")
        .bind(visit)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(stored.get("internal-reference").is_none());
    let leaked: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM event WHERE data::text LIKE $1)")
            .bind(format!("%{MARKER}%"))
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert!(!leaked);
    ctx.close().await;
}
