//! Site-reference routing and authority through the regular intake and offer paths.

mod common;

use axum::http::StatusCode;
use common::{Options, ctx_with, data_dir_with, repo};
use serde_json::{Value, json};

#[test]
fn field_steps_can_round_trip_every_reviewed_result_binding() {
    for binding in fieldlink_core::catalog::ResultField::ALL {
        let json = json!(binding);
        let wire: fieldlinkd::api::CaptureFills = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(json!(wire), json);
    }
}

async fn refusals(ctx: &common::Ctx, body: &Value, grants: &Value, set: &impl Fn(&Value)) {
    for (key, wrong, reason) in [
        ("client", json!("another-client"), "Auftragstyp"),
        ("assets", json!(["another-asset"]), "Anlagen"),
        ("job_type", json!("telco-repair"), "Auftragstyp"),
        ("scope", json!("another-lot"), "Rahmenvertrag"),
        ("active", json!(false), "Tag"),
        ("valid_until", json!("2026-01-01"), "Tag"),
        (
            "permitted_framework",
            json!("another-firm"),
            "Rahmenvertrag",
        ),
    ] {
        let mut altered = grants.clone();
        altered[0][key] = wrong;
        set(&altered);
        let report = ctx.post("/api/v1/jobs?dry_run=true", body.clone()).await;
        assert_eq!(report["summary"]["uncovered"], 1, "{key}: {report}");
        let refusal = &report["uncovered"][0];
        assert_eq!(refusal["postcode"], Value::Null);
        assert!(
            refusal["sentence"].as_str().unwrap().contains(reason),
            "{key}: {refusal}"
        );
    }
    set(&json!([grants[0], grants[0]]));
    let held = ctx.post("/api/v1/jobs?dry_run=true", body.clone()).await;
    assert_eq!(held["summary"]["uncovered"], 1);
    assert!(
        held["uncovered"][0]["sentence"]
            .as_str()
            .unwrap()
            .contains("mehrere")
    );
    assert_eq!(ctx.count("job").await, 0);
}

async fn assign(ctx: &common::Ctx, firm: &str, id: uuid::Uuid) {
    let assignment = ctx
        .with(
            firm,
            "POST",
            "/api/v1/firm/assignments",
            Some(json!({
                "person":"jonas-keller","day":"2026-11-19","jobs":[id]
            })),
        )
        .await;
    assert_eq!(assignment.status, StatusCode::OK, "{}", assignment.text());
}

async fn visible_after_withdrawal(ctx: &common::Ctx, firm: &str, monteur: &str) {
    for (key, path) in [
        (firm, "/api/v1/firm/jobs?limit=1"),
        (monteur, "/api/v1/field/jobs?day=2026-11-19"),
    ] {
        let visible = ctx.with(key, "GET", path, None).await;
        assert_eq!(visible.status, StatusCode::OK, "{}", visible.text());
        assert!(visible.text().contains("W-001"), "{}", visible.text());
        assert!(!visible.text().contains("W-002"), "{}", visible.text());
        assert!(!visible.text().contains("Technikraum West"));
    }
}

#[tokio::test]
async fn site_routing_requires_one_live_grant_and_never_invents_a_customer() {
    let example = repo().join("examples/field-work");
    let data = data_dir_with("", str::to_owned);
    std::fs::copy(
        example.join("frameworks/elektro-meier.toml"),
        data.join("frameworks/elektro-meier.toml"),
    )
    .unwrap();
    let file = data.join("site-authority.json");
    let grants: Value =
        serde_json::from_slice(&std::fs::read(example.join("site-authority.json")).unwrap())
            .unwrap();
    let set = |value: &Value| std::fs::write(&file, serde_json::to_vec(value).unwrap()).unwrap();
    set(&grants);
    let options = Options {
        catalog_dir: repo().join("catalog/example-field-work"),
        data_dir: data.clone(),
        ..Options::default()
    };
    let Some(ctx) = ctx_with(options).await else {
        std::fs::remove_dir_all(data).unwrap();
        return;
    };
    let job: Value =
        serde_json::from_slice(&std::fs::read(example.join("hems-commissioning.json")).unwrap())
            .unwrap();
    let body = json!({"documents":[job]});
    refusals(&ctx, &body, &grants, &set).await;
    set(&grants);
    let csv = b"reference;type;due;asset;site_ref\nSHEET-2;hems-commissioning;2027-02-02;demo-asset-2;plant-demo/cabinet-02\n";
    let imported = ctx.import("sites.csv", csv).await;
    assert_eq!(imported["summary"]["created"], 1, "{imported}");
    assert_eq!(imported["summary"]["uncovered"], 0);
    let report = ctx.post("/api/v1/jobs", body).await;
    assert_eq!(report["summary"]["created"], 1);
    assert_eq!(report["summary"]["uncovered"], 0);
    let package = report["packages"][0]["id"].as_str().unwrap();
    let id = ctx.job_of("W-002").await;
    let detail = ctx.get(&format!("/api/v1/jobs/{id}")).await;
    assert_eq!(detail["location_label"], "Technikraum West", "{detail}");
    assert!(detail["postcode"].is_null() && detail["customer_name"].is_null());
    set(&json!([]));
    let call = format!("/api/v1/packages/{package}/call-off");
    assert_eq!(
        ctx.call("POST", &call, Some(json!({}))).await.0,
        StatusCode::CONFLICT
    );
    set(&grants);
    ctx.take(package).await;
    let firm = ctx.mailed_firm_key().await;
    let list = ctx
        .with(&firm, "GET", "/api/v1/firm/jobs?site_only=true", None)
        .await
        .json();
    assert_eq!(list["items"][0]["reference"], "W-002", "{list}");
    assert_eq!(list["items"][0]["location_label"], "Technikraum West");
    let (monteur, _, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    assign(&ctx, &firm, id).await;
    let detail_path = format!("/api/v1/field/jobs/{id}");
    let detail = ctx.with(&monteur, "GET", &detail_path, None).await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.text());
    assert!(detail.text().contains("data.record_b64"));
    let postal: Value =
        serde_json::from_slice(&std::fs::read(example.join("telco-repair.json")).unwrap()).unwrap();
    let received = ctx
        .post("/api/v1/jobs", json!({"documents":[postal]}))
        .await;
    ctx.take(received["packages"][0]["id"].as_str().unwrap())
        .await;
    let repair = ctx.job_of("W-001").await;
    assign(&ctx, &firm, repair).await;
    set(&json!([]));
    visible_after_withdrawal(&ctx, &firm, &monteur).await;
    let hidden = ctx
        .with(&firm, "GET", &format!("/api/v1/firm/jobs/{id}"), None)
        .await;
    assert_eq!(hidden.status, StatusCode::CONFLICT);
    let refused = ctx
        .with(
            &monteur,
            "POST",
            &format!("/api/v1/field/jobs/{id}/visit"),
            Some(json!({})),
        )
        .await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    let visits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM visit WHERE job_id = $1")
        .bind(id)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(visits, 0);
    ctx.close().await;
    std::fs::remove_dir_all(data).unwrap();
}
