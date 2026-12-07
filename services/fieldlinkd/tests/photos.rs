//! Photos: what an upload must be, what is stored of it, and who reads it.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, Ctx, Options, SUBSCRIBER, ctx, document, photo, submission};
use fieldlink_service::blobs;
use fieldlinkd::load;
use serde_json::{Value, json};
use uuid::Uuid;

const FIRM: &str = "elektro-meier";
const TODAY: &str = "2026-11-19";

/// Jonas with an open visit of PM-4712: his key, the job and the visit.
async fn visiting(ctx: &Ctx) -> (String, Uuid, Uuid) {
    ctx.taken_sample().await;
    let (key, monteur, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let job: Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-4712'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    ctx.assign(monteur, &[job], TODAY).await;
    let visit = ctx.start(&key, job).await;
    (key, job, visit)
}

/// A JPEG that is only its header: a frame of `width` × `height` and no picture.
fn header_only(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08];
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
    bytes
}

/// A segment `FF <marker>` with its length and payload.
fn segment(marker: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0xFF, marker];
    bytes.extend_from_slice(&u16::try_from(payload.len() + 2).unwrap().to_be_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

async fn photos(ctx: &Ctx) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM photo")
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn what_is_no_photo_is_refused_with_its_sentence_and_the_service_keeps_answering() {
    let Some(ctx) = ctx().await else { return };
    let (key, _, visit) = visiting(&ctx).await;
    let sharp = photo("alt-zaehler.jpg");
    let put = |capture: &'static str, bytes: Vec<u8>| ctx.put_photo(&key, visit, capture, bytes);

    let mut big = sharp.clone();
    big.resize(7 * 1024 * 1024, 0);
    let png = [
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..],
        &[0; 64],
    ]
    .concat();
    // The app sends baseline pictures; a progressive one is refused by name, before
    // any of it is decoded.
    let frame = sharp.windows(2).position(|pair| pair == [0xFF, 0xC0]);
    let mut progressive = sharp.clone();
    progressive[frame.unwrap() + 1] = 0xC2;
    let markup = b"<html><script>alert(1)</script></html>".to_vec();
    let refusals = [
        (big, StatusCode::PAYLOAD_TOO_LARGE, "limit", "6 MB"),
        (
            progressive,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "progressives JPEG. Angenommen werden nur Baseline-JPEGs",
        ),
        (
            markup,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "kein JPEG",
        ),
        // The header alone decides: nothing of 65,535 × 65,535 pixels is decoded.
        (
            header_only(u16::MAX, u16::MAX),
            StatusCode::PAYLOAD_TOO_LARGE,
            "limit",
            "4.096",
        ),
        (
            header_only(200, 120),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid-input",
            "zu klein",
        ),
        (
            png,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "kein JPEG",
        ),
        (
            sharp[..sharp.len() / 2].to_vec(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "kein JPEG",
        ),
        (
            header_only(1024, 768),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "kein JPEG",
        ),
        (
            Vec::new(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported-file",
            "kein JPEG",
        ),
    ];
    for (bytes, status, code, words) in refusals {
        let size = bytes.len();
        let answer = put("old-photo", bytes).await;
        assert_eq!(answer.status, status, "{size} bytes: {}", answer.text());
        let body = answer.json();
        assert_eq!(body["code"], code, "{size} bytes");
        assert!(body["detail"].as_str().unwrap().contains(words), "{body}");
    }
    // Only a photo capture of the job type, or the outcome, takes a photo.
    for capture in ["marks", "old-serial", "nothing", "OUTCOME"] {
        let answer = put(capture, sharp.clone()).await;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{capture}");
    }
    assert_eq!(photos(&ctx).await, 0);
    let bad = "/api/v1/field/visits/not-an-id/photos/old-photo";
    let answer = ctx.with(&key, "GET", bad, None).await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.json()["code"], "not-found");

    // The service still takes a photo, and says what it measured.
    let stored = put("old-photo", sharp.clone()).await;
    assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.text());
    let stored = stored.json();
    assert_eq!(stored["capture"], "old-photo");
    assert_eq!(stored["upload"], 1);
    assert_eq!(stored["sharp"], true);
    assert_eq!(stored["may_keep"], false);
    assert_eq!(stored["threshold"], 100);
    assert!(stored["sharpness"].as_u64().unwrap() >= 100);
    assert_eq!(
        (&stored["width"], &stored["height"]),
        (&json!(1600), &json!(1200))
    );

    // A photo that is not sharp may be kept from the third picture on.
    for upload in 1..=3_u8 {
        let blurred = put("new-photo", common::blurred(100 + upload)).await.json();
        assert_eq!(blurred["sharp"], false, "{blurred}");
        assert!(blurred["sharpness"].as_u64().unwrap() < 100);
        assert_eq!(blurred["upload"], upload);
        assert_eq!(blurred["may_keep"], upload >= 3, "upload {upload}");
    }
    let outcome = put("outcome", photo("tuer.jpg")).await;
    assert_eq!(outcome.status, StatusCode::CREATED);

    // 40 uploads a visit, and no more.
    for shade in 5..40 {
        let answer = put("old-photo", common::blurred(shade)).await;
        assert_eq!(answer.status, StatusCode::CREATED);
    }
    assert_eq!(photos(&ctx).await, 40);
    let over = put("old-photo", sharp.clone()).await;
    assert_eq!(over.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(over.json()["code"], "limit");
    // A full visit is refused before its body is looked at: what is no picture at
    // all gets the same answer, so nothing was read or decoded for it.
    let unread = put("old-photo", b"no picture".to_vec()).await;
    assert_eq!(unread.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(unread.json(), over.json());
    assert_eq!(photos(&ctx).await, 40);
    let detail = ctx.with(&key, "GET", "/api/v1/field", None).await;
    assert_eq!(detail.status, StatusCode::OK);

    // A visit that ended takes nothing more.
    let abandon = format!("/api/v1/field/visits/{visit}/abandon");
    ctx.with(&key, "POST", &abandon, Some(json!({}))).await;
    let late = put("old-photo", sharp).await;
    assert_eq!(late.status, StatusCode::CONFLICT);
    assert_eq!(late.json()["code"], "wrong-state");
    assert_eq!(photos(&ctx).await, 0, "an abandoned visit keeps no photo");
    ctx.close().await;
}

#[tokio::test]
async fn a_photo_is_stored_without_its_metadata_and_served_as_a_picture_only() {
    let Some(ctx) = ctx().await else { return };
    let (key, _, visit) = visiting(&ctx).await;
    // Position, model, time and a thumbnail in Exif, XMP beside it, a comment, a
    // thumbnail in a JFIF extension, a comment after the scan, and markup after
    // the picture's end.
    let plain = photo("alt-zaehler.jpg");
    let exif = [
        &b"Exif\0\0"[..],
        b"GPSLatitude 51.9607 GPSLongitude 7.6261 ",
        b"Model Quastenflosser-Phone ",
        b"DateTimeOriginal 2026:11:19 10:31:07 ",
        b"THUMBNAIL-ZQ-0001",
    ]
    .concat();
    let xmp = [
        &b"http://ns.adobe.com/xap/1.0/\0"[..],
        b"<x:xmpmeta>XMP-ZQ-0002</x:xmpmeta>",
    ]
    .concat();
    let markup = b"<script>alert('ZQ-0004')</script>";
    assert!(plain.ends_with(&[0xFF, 0xD9]));
    let dressed = [
        &plain[..2],
        &segment(0xE0, b"JFXX\0\x13THUMB-ZQ-0005"),
        &segment(0xE1, &exif),
        &segment(0xE1, &xmp),
        &segment(0xFE, b"COMMENT-ZQ-0003"),
        &plain[2..plain.len() - 2],
        &segment(0xFE, b"AFTER-SCAN-ZQ-0006"),
        &segment(0xE1, b"Exif\0\0AFTER-SCAN-ZQ-0007"),
        &[0xFF, 0xD9],
        &markup[..],
        b"TRAILER-ZQ-0008",
    ]
    .concat();
    let stored = ctx.put_photo(&key, visit, "old-photo", dressed).await;
    assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.text());
    let stored = stored.json();
    let digest = stored["digest"].as_str().unwrap().to_owned();

    let path = format!("/api/v1/field/visits/{visit}/photos/{digest}");
    let read = ctx.with(&key, "GET", &path, None).await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.headers["content-type"], "image/jpeg");
    assert_eq!(read.headers["x-content-type-options"], "nosniff");
    assert_eq!(
        read.headers["content-security-policy"],
        "default-src 'none'; sandbox"
    );
    assert_eq!(read.headers["cache-control"], "private, no-store");
    assert_eq!(
        read.headers["content-disposition"],
        format!("inline; filename=\"{}.jpg\"", &digest[7..19])
    );
    let text = String::from_utf8_lossy(&read.bytes).into_owned();
    for hidden in [
        "GPSLatitude",
        "51.9607",
        "Quastenflosser",
        "2026:11:19",
        "THUMBNAIL-ZQ",
        "XMP-ZQ",
        "COMMENT-ZQ",
        "THUMB-ZQ",
        "AFTER-SCAN-ZQ",
        "TRAILER-ZQ",
        "ZQ-0004",
        "script",
        "JFXX",
        "Exif",
        "xmpmeta",
    ] {
        assert!(
            !text.contains(hidden),
            "{hidden} is still in the stored photo"
        );
    }
    assert!(read.bytes.ends_with(&[0xFF, 0xD9]));
    // The digest is that of what is stored, and the same picture without metadata
    // is the same file: sent again, it is the photo already held.
    assert_eq!(blobs::digest_of(&read.bytes), digest);
    assert_eq!(stored["bytes"], json!(read.bytes.len()));
    let again = ctx.put_photo(&key, visit, "old-photo", plain.clone()).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(again.json(), stored);
    assert_eq!(
        blobs::digest_of(&fieldlink_core::jpeg::strip_metadata(&plain).unwrap()),
        digest
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_photo_is_found_only_by_who_may_see_it_and_only_through_its_own_job() {
    let Some(ctx) = ctx().await else { return };
    let (key, job, visit) = visiting(&ctx).await;
    let old = ctx
        .stored_photo(&key, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let new = ctx
        .stored_photo(&key, visit, "new-photo", "neu-zaehler.jpg")
        .await;
    let retake = ctx
        .stored_photo(&key, visit, "new-photo", "schrank.jpg")
        .await;
    let other_firm = ctx.firm_key("andere-firma").await;
    let (kemal, _, _) = ctx.monteur_key(FIRM, "kemal-aydin").await;
    let other_job: Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-4711'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let own = format!("/api/v1/field/visits/{visit}/photos/{old}");
    let desk = format!("/api/v1/jobs/{job}/photos/{old}");
    let office = format!("/api/v1/firm/jobs/{job}/photos/{old}");

    // While the visit is open the photo is its Monteur's alone.
    assert_eq!(
        ctx.with(&key, "GET", &own, None).await.status,
        StatusCode::OK
    );
    assert_eq!(
        ctx.with(&kemal, "GET", &own, None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.with(COORDINATOR, "GET", &desk, None).await.status,
        StatusCode::NOT_FOUND
    );
    let firm = ctx.mailed_firm_key().await;
    assert_eq!(
        ctx.with(&firm, "GET", &office, None).await.status,
        StatusCode::NOT_FOUND
    );

    // A digest is a name, never a path.
    let hex = &old[7..];
    for crafted in [
        "sha256:..%2F..%2F..%2Fetc%2Fpasswd".to_owned(),
        format!("sha256:{}", hex.to_uppercase()),
        format!("sha256:{}", &hex[..63]),
        format!("sha256:{hex}0"),
        hex.to_owned(),
        format!("sha256:{}%2F..%2F{}", &hex[..2], hex),
        format!("md5:{hex}"),
    ] {
        let path = format!("/api/v1/field/visits/{visit}/photos/{crafted}");
        let answer = ctx.with(&key, "GET", &path, None).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{crafted}");
    }

    let body = submission("1ESY1160131375", &old, &retake);
    let done = ctx
        .with(
            &key,
            "POST",
            &format!("/api/v1/field/visits/{visit}/submit"),
            Some(body),
        )
        .await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());

    // Closed: the evidence is the Auftraggeber's and the firm's, the retake is gone.
    assert_eq!(
        ctx.with(&key, "GET", &own, None).await.status,
        StatusCode::NOT_FOUND
    );
    for (token, path) in [(COORDINATOR, &desk), (firm.as_str(), &office)] {
        let read = ctx.with(token, "GET", path, None).await;
        assert_eq!(read.status, StatusCode::OK, "{path}");
        assert_eq!(read.headers["x-content-type-options"], "nosniff");
        assert_eq!(blobs::digest_of(&read.bytes), old);
    }
    let dropped = format!("/api/v1/jobs/{job}/photos/{new}");
    assert_eq!(
        ctx.with(COORDINATOR, "GET", &dropped, None).await.status,
        StatusCode::NOT_FOUND
    );
    assert!(
        ctx.state.blobs.get(&new).is_none(),
        "the retake's file is removed"
    );
    let nobody = ctx.request("GET", &desk, &[], None).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
    let subscriber = ctx.with(SUBSCRIBER, "GET", &desk, None).await;
    assert_eq!(subscriber.status, StatusCode::FORBIDDEN);
    let theirs = ctx.with(&other_firm, "GET", &office, None).await;
    assert_eq!(theirs.status, StatusCode::NOT_FOUND);
    for path in [
        format!("/api/v1/jobs/{other_job}/photos/{old}"),
        format!("/api/v1/firm/jobs/{other_job}/photos/{old}"),
    ] {
        let token = if path.contains("/firm/") {
            firm.as_str()
        } else {
            COORDINATOR
        };
        let elsewhere = ctx.with(token, "GET", &path, None).await;
        assert_eq!(elsewhere.status, StatusCode::NOT_FOUND, "{path}");
    }

    // A file that changed on disk is not served.
    let file = ctx.state.config.blob_dir.join(&hex[..2]).join(hex);
    let mut changed = std::fs::read(&file).unwrap();
    let last = changed.len() - 3;
    changed[last] ^= 0x55;
    std::fs::write(&file, changed).unwrap();
    assert_eq!(
        ctx.with(COORDINATOR, "GET", &desk, None).await.status,
        StatusCode::NOT_FOUND
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_rendition_is_refused_to_whoever_may_not_see_its_photo() {
    let Some(ctx) = ctx().await else { return };
    let (key, job, visit) = visiting(&ctx).await;
    let old = ctx
        .stored_photo(&key, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let new = ctx
        .stored_photo(&key, visit, "new-photo", "neu-zaehler.jpg")
        .await;
    let (kemal, _, _) = ctx.monteur_key(FIRM, "kemal-aydin").await;
    let other_firm = ctx.firm_key("andere-firma").await;
    let firm = ctx.mailed_firm_key().await;
    let own = format!("/api/v1/field/visits/{visit}/photos/{old}?w=480");
    let desk = format!("/api/v1/jobs/{job}/photos/{old}?w=480");
    let office = format!("/api/v1/firm/jobs/{job}/photos/{old}?w=480");
    let width = |bytes: &[u8]| {
        let frame = fieldlink_core::jpeg::frame(bytes).unwrap();
        (frame.width, frame.height)
    };

    // Open: the rendition, like the photo, is its Monteur's alone.
    let mine = ctx.with(&key, "GET", &own, None).await;
    assert_eq!(mine.status, StatusCode::OK, "{}", mine.text());
    assert_eq!(width(&mine.bytes), (480, 360));
    for (token, path) in [
        (kemal.as_str(), &own),
        (COORDINATOR, &desk),
        (firm.as_str(), &office),
    ] {
        let refused = ctx.with(token, "GET", path, None).await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{path}");
    }

    let body = submission("1ESY1160131375", &old, &new);
    let submit = format!("/api/v1/field/visits/{visit}/submit");
    let done = ctx.with(&key, "POST", &submit, Some(body)).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());

    // Closed: the Desk and the firm read it with the photo's headers; nobody else does.
    for (token, path) in [(COORDINATOR, &desk), (firm.as_str(), &office)] {
        let read = ctx.with(token, "GET", path, None).await;
        assert_eq!(read.status, StatusCode::OK, "{path}");
        assert_eq!(read.bytes, mine.bytes, "made once, kept");
        assert_eq!(read.headers["content-type"], "image/jpeg");
        assert_eq!(read.headers["x-content-type-options"], "nosniff");
        assert_eq!(read.headers["cache-control"], "private, no-store");
        assert_eq!(
            read.headers["content-security-policy"],
            "default-src 'none'; sandbox"
        );
    }
    assert_eq!(
        ctx.state.blobs.get_variant(&old, "w480").as_deref(),
        Some(&mine.bytes[..])
    );
    assert_eq!(
        ctx.with(&key, "GET", &own, None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.with(&other_firm, "GET", &office, None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.with(SUBSCRIBER, "GET", &desk, None).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ctx.request("GET", &desk, &[], None).await.status,
        StatusCode::UNAUTHORIZED
    );
    let other_job: Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-4711'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let elsewhere = format!("/api/v1/jobs/{other_job}/photos/{old}?w=480");
    assert_eq!(
        ctx.with(COORDINATOR, "GET", &elsewhere, None).await.status,
        StatusCode::NOT_FOUND
    );

    // One width only; the original stays what it was.
    let other = format!("/api/v1/jobs/{job}/photos/{old}?w=1200");
    let refused = ctx.with(COORDINATOR, "GET", &other, None).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()["code"], "invalid-input");
    let full = format!("/api/v1/jobs/{job}/photos/{old}");
    let original = ctx.with(COORDINATOR, "GET", &full, None).await;
    assert_eq!(blobs::digest_of(&original.bytes), old);
    assert_eq!(width(&original.bytes), (1600, 1200));
    ctx.close().await;
}

#[tokio::test]
async fn a_photo_is_held_against_the_threshold_its_job_was_created_under() {
    let Some(ctx) = ctx().await else { return };
    let (key, _, visit) = visiting(&ctx).await;
    // The service starts again over the same database with another threshold.
    let options = Options {
        catalog_dir: common::catalog_with_threshold(50),
        ..Options::default()
    };
    let mut config = common::config(&options, "postgres://unused");
    config.blob_dir.clone_from(&ctx.state.config.blob_dir);
    let loaded = load::load(&config.catalog_dir, &config.data_dir).unwrap();
    let restarted =
        fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
            .await
            .unwrap();
    assert_eq!(restarted.catalog.sharp_threshold(), 50);
    let later = Ctx {
        app: fieldlinkd::router(restarted.clone()),
        state: restarted,
        ..ctx
    };
    let stored = later
        .put_photo(&key, visit, "old-photo", photo("alt-zaehler.jpg"))
        .await;
    assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.text());
    assert_eq!(stored.json()["threshold"], 100);

    // The visit is decided and its result written under the version of its job:
    // the result states that version and the threshold the photos were held to.
    let old = stored.json()["digest"].as_str().unwrap().to_owned();
    let new = later
        .stored_photo(&key, visit, "new-photo", "neu-zaehler.jpg")
        .await;
    let path = format!("/api/v1/field/visits/{visit}/submit");
    let body = common::submission("1ESY1160131375", &old, &new);
    let done = later.with(&key, "POST", &path, Some(body)).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());
    let (first_job, version): (Uuid, String) =
        sqlx::query_as("SELECT id, catalog_version FROM job WHERE reference = 'PM-4712'")
            .fetch_one(&later.pool)
            .await
            .unwrap();
    assert_ne!(version, later.state.catalog.version().as_str());
    let result = later.get(&format!("/api/v1/jobs/{first_job}/result")).await;
    assert_eq!(result["job"]["catalog_version"], json!(version));
    for device in ["old_device", "new_device"] {
        assert_eq!(result[device]["photo"]["threshold"], 100, "{result}");
    }
    let held: (String, Vec<i32>) = sqlx::query_as(
        "SELECT v.catalog_version, array_agg(DISTINCT p.threshold)
         FROM visit v JOIN photo p ON p.visit_id = v.id WHERE v.id = $1 GROUP BY v.id",
    )
    .bind(visit)
    .fetch_one(&later.pool)
    .await
    .unwrap();
    assert_eq!(held, (version, vec![100]));

    // A job created now is held against the new one.
    let mut now = document("PM-9002");
    now["not_before"] = json!(TODAY);
    let made = later
        .post("/api/v1/jobs", json!({ "documents": [now] }))
        .await;
    later
        .take(made["packages"][0]["id"].as_str().unwrap())
        .await;
    let job: Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-9002'")
        .fetch_one(&later.pool)
        .await
        .unwrap();
    let monteur: Uuid = sqlx::query_scalar("SELECT id FROM monteur WHERE person = 'jonas-keller'")
        .fetch_one(&later.pool)
        .await
        .unwrap();
    later.assign(monteur, &[job], TODAY).await;
    let second = later.start(&key, job).await;
    let stored: Value = later
        .put_photo(&key, second, "old-photo", photo("alt-zaehler.jpg"))
        .await
        .json();
    assert_eq!(stored["threshold"], 50);
    later.close().await;
}

/// A drawn picture of 12 megapixels with fine lines and grain, encoded so that the
/// file has about 2 MB, as a phone's camera writes one.
fn large_photo() -> Vec<u8> {
    let (width, height) = (4000_u16, 3000_u16);
    let mut pixels = Vec::with_capacity(usize::from(width) * usize::from(height));
    let mut grain = 0x2545_F491_u32;
    for y in 0..u32::from(height) {
        for x in 0..u32::from(width) {
            // An xorshift for the grain; a grid of lines for the edges.
            grain ^= grain << 13;
            grain ^= grain >> 17;
            grain ^= grain << 5;
            let line = if x % 40 < 2 || y % 40 < 2 { 40 } else { 170 };
            pixels.push(u8::try_from((line + (grain % 24)).min(255)).unwrap());
        }
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 76)
        .encode(&pixels, width, height, jpeg_encoder::ColorType::Luma)
        .unwrap();
    out
}

/// A photo of 2 MB and 12 megapixels: the service checks, strips, decodes, measures
/// and stores it and answers in under 1.5 s. Run in release mode: `just
/// test-release`.
#[tokio::test]
#[ignore = "a performance budget; run in release mode"]
async fn a_photo_of_two_megabytes_is_answered_within_its_budget() {
    let Some(ctx) = ctx().await else { return };
    let (key, _, visit) = visiting(&ctx).await;
    let large = large_photo();
    assert!(
        (2_000_000..3_000_000).contains(&large.len()),
        "{} bytes",
        large.len()
    );
    let mut worst = std::time::Duration::ZERO;
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let stored = ctx.put_photo(&key, visit, "old-photo", large.clone()).await;
        worst = worst.max(started.elapsed());
        assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.text());
        assert_eq!(stored.json()["width"], 4000);
    }
    println!(
        "a photo of {} bytes and 4,000 × 3,000: {worst:?}",
        large.len()
    );
    assert!(worst.as_millis() < 1500, "the upload took {worst:?}");
    ctx.close().await;
}
