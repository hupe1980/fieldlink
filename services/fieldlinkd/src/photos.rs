//! Photos: taken in from the field app and served to whoever may see the job or the visit
//! they belong to. A photo is found only through the job or visit in its address,
//! and every byte that was uploaded is served as a picture and as nothing else.

use axum::Json;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::catalog::CaptureKind;
use fieldlink_core::limits::{Limit, MAX_PHOTO_BYTES, MAX_PHOTOS_PER_VISIT};
use fieldlink_core::{Refusal, RefusalCode, explain, jpeg, photo};
use fieldlink_service::auth::{CoordinatorOrSystem, FieldApp, FirmOffice};
use fieldlink_service::{Problem, ProblemCode, blobs, tx};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use uuid::Uuid;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::api::{self, ApiIdAnd, ApiQuery};
use crate::state::{ApiResult, AppState, rfc3339};
use crate::visits::job_type_at;

/// The capture an outcome's photo is uploaded under.
pub const OUTCOME: &str = "outcome";
/// The pictures decoded at a time.
pub const DECODES: usize = 2;
/// The width of the one rendition: a screen's small picture, at twice its size.
pub const RENDITION_WIDTH: u32 = 480;
/// The rendition's name in the store.
const RENDITION: &str = "w480";
/// What the rendition's encoder is asked for; small pictures show no difference.
const RENDITION_QUALITY: u8 = 80;

/// The uploads of a visit, each with how many different pictures its capture had
/// by then: a file sent again is no retake. `$2` and `$3` narrow to one upload.
const UPLOADS: &str = "
    SELECT p.digest, p.capture, p.bytes, p.width, p.height, p.sharpness, p.brightness,
           p.threshold, p.upload, p.created_at,
           (SELECT COUNT(DISTINCT q.digest) FROM photo q
            WHERE q.visit_id = p.visit_id AND q.capture = p.capture AND q.upload <= p.upload)
               AS pictures
    FROM photo p
    WHERE p.visit_id = $1 AND ($2::text IS NULL OR p.capture = $2)
      AND ($3::smallint IS NULL OR p.upload = $3)
    ORDER BY p.capture, p.upload";

/// Serialises the store's file of a digest with the rows that name it: an upload
/// writes the file and a clean-up removes it under this lock, so a file is never
/// removed under an upload that has not committed yet.
pub async fn lock_blob(conn: &mut PgConnection, digest: &str) -> ApiResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("blob:{digest}"))
        .execute(conn)
        .await?;
    Ok(())
}

/// A refusal of the domain crate as the route answers it.
fn refused(refusal: Refusal) -> Problem {
    let code = match refusal.code {
        RefusalCode::UnsupportedFile => ProblemCode::UnsupportedFile,
        RefusalCode::Limit(_) => ProblemCode::Limit,
        _ => ProblemCode::InvalidInput,
    };
    Problem::new(code, refusal.sentence)
}

fn limit(limit: Limit) -> Problem {
    Problem::new(ProblemCode::Limit, explain::limit(limit))
}

/// A stored upload as the interface states it.
fn view(row: &PgRow) -> ApiResult<api::Photo> {
    let number = |column: &str| {
        row.try_get::<i32, _>(column)
            .map(|value| u32::try_from(value).unwrap_or(0))
    };
    let (sharpness, threshold) = (number("sharpness")?, number("threshold")?);
    let upload = u32::try_from(row.try_get::<i16, _>("upload")?).unwrap_or(0);
    let pictures = u32::try_from(row.try_get::<i64, _>("pictures")?).unwrap_or(0);
    let sharp = sharpness >= threshold;
    Ok(api::Photo {
        digest: row.try_get("digest")?,
        capture: row.try_get("capture")?,
        bytes: number("bytes")?,
        width: number("width")?,
        height: number("height")?,
        sharpness,
        brightness: u32::try_from(row.try_get::<i16, _>("brightness")?).unwrap_or(0),
        threshold,
        sharp,
        upload,
        may_keep: !sharp && photo::may_keep(pictures),
        created_at: rfc3339(row.try_get("created_at")?),
    })
}

/// Every upload of a visit, the newest of each capture last.
pub async fn of_visit(conn: &mut PgConnection, visit: Uuid) -> ApiResult<Vec<api::Photo>> {
    let rows = sqlx::query(UPLOADS)
        .bind(visit)
        .bind(None::<String>)
        .bind(None::<i16>)
        .fetch_all(conn)
        .await?;
    rows.iter().map(view).collect()
}

/// The luminance of a JPEG, decoded within the size the header declared. The
/// decoder is the one place that reads untrusted pixels: it runs off the request
/// threads, and whatever it does with a hostile file ends as a refusal.
async fn luminance(bytes: Vec<u8>, frame: jpeg::Frame) -> ApiResult<(Vec<u8>, Vec<u8>)> {
    let decoded = tokio::task::spawn_blocking(move || {
        // Strict: a picture that ends early is no picture.
        let options = DecoderOptions::default()
            .set_strict_mode(true)
            .set_max_width(usize::from(frame.width))
            .set_max_height(usize::from(frame.height))
            .jpeg_set_out_colorspace(ColorSpace::Luma);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&bytes), options);
        let luma = decoder.decode().ok();
        let size = decoder.dimensions();
        drop(decoder);
        (bytes, luma, size)
    })
    .await;
    let expected = (usize::from(frame.width), usize::from(frame.height));
    match decoded {
        Ok((bytes, Some(luma), Some(size)))
            if size == expected && luma.len() == expected.0 * expected.1 =>
        {
            Ok((bytes, luma))
        }
        // A decoder that failed, panicked or found another picture than the header said.
        _ => Err(refused(Refusal::not_a_jpeg())),
    }
}

/// Takes a photo in: checks, strips and measures it, and says whether it is sharp.
///
/// The body is the JPEG. Its metadata is removed before it is stored; the digest in the
/// answer is that of the stored bytes.
#[utoipa::path(
    put, path = "/api/v1/field/visits/{id}/photos/{photo}", operation_id = "field_photo_upload", tag = "field",
    params(("id" = Uuid, Path, description = "His open visit."), ("photo" = String, Path, description = "The id of a photo capture of the job type, or `outcome` for the photo of an outcome.")),
    request_body(content = api::Jpeg, content_type = "image/jpeg", description = "The photo: a JPEG of at most 6 MB, no side above 4,096 pixels, the long side at least 256."),
    responses(
        (status = 201, description = "The stored photo with its measure. `sharp` is the service's verdict; `may_keep` says whether a photo that is not sharp may be kept with a reason.", body = api::Photo),
        (status = 200, description = "The same picture for the same capture again, after a lost answer: the photo already held, stored once.", body = api::Photo),
        (status = "default", description = "A refusal: `unsupported-file` for what is no JPEG by its content or cannot be decoded, `limit` for bytes, pixels or the 41st upload of a visit, `invalid-input` for a picture that is too small or a capture that takes no photo, `wrong-state` for a visit that has ended.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
#[allow(
    clippy::too_many_lines,
    reason = "the checks of an upload in the order they must run, then its one transaction"
)]
pub async fn field_photo_upload(
    State(state): State<AppState>,
    who: FieldApp,
    ApiIdAnd(id, capture): ApiIdAnd,
    request: Request,
) -> ApiResult<(StatusCode, Json<api::Photo>)> {
    // Whose visit it is comes first: a visit of somebody else takes no byte.
    let visit = sqlx::query(
        "SELECT v.state, v.catalog_version, j.job_type FROM visit v JOIN job j ON j.id = v.job_id
         WHERE v.id = $1 AND v.monteur_id = $2",
    )
    .bind(id)
    .bind(who.monteur_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(Problem::not_found)?;
    let closed = || Problem::new(ProblemCode::WrongState, explain::visit_closed());
    if visit.try_get::<String, _>("state")? != "open" {
        return Err(closed());
    }
    let version: String = visit.try_get("catalog_version")?;
    let job_type: String = visit.try_get("job_type")?;
    let (catalog, job_type) = job_type_at(&state, &version, &job_type).await?;
    let takes_photo = capture == OUTCOME
        || job_type.captures().any(|(_, known)| {
            known.id.as_str() == capture && matches!(known.kind, CaptureKind::Photo { .. })
        });
    if !takes_photo {
        return Err(Problem::invalid(explain::photo_capture_unknown()));
    }
    // A visit that is full takes no byte and decodes nothing; the transaction
    // below counts again under the visit's lock.
    let most = i64::try_from(MAX_PHOTOS_PER_VISIT).unwrap_or(i64::MAX);
    let uploads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM photo WHERE visit_id = $1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    if uploads >= most {
        return Err(limit(Limit::PhotosPerVisit));
    }

    let body: Body = request.into_body();
    let bytes = axum::body::to_bytes(body, MAX_PHOTO_BYTES)
        .await
        .map_err(|_| limit(Limit::PhotoBytes))?;
    // The header decides size and kind before any pixel is decoded.
    let frame = jpeg::frame(&bytes).map_err(refused)?;
    let (width, height) = (u32::from(frame.width), u32::from(frame.height));
    photo::check_size(width, height).map_err(refused)?;
    let stripped = jpeg::strip_metadata(&bytes).map_err(refused)?;
    drop(bytes);
    let (stripped, luma) = {
        let _decoding = state.decodes.acquire().await;
        luminance(stripped, frame).await?
    };
    let measure = photo::measure(&luma, width, height).map_err(refused)?;
    drop(luma);
    let threshold = catalog.sharp_threshold();

    let size = i32::try_from(stripped.len()).map_err(|_| Problem::internal())?;
    let digest = blobs::digest_of(&stripped);

    let mut tx = tx::begin(&state.pool).await?;
    // The visit's row orders its uploads and holds the visit open meanwhile.
    let open: String = sqlx::query_scalar("SELECT state FROM visit WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if open != "open" {
        return Err(closed());
    }
    // The same picture sent again after a lost answer is the one already held.
    let held: Option<i16> = sqlx::query_scalar(
        "SELECT upload FROM photo WHERE visit_id = $1 AND capture = $2 AND digest = $3
         ORDER BY upload DESC LIMIT 1",
    )
    .bind(id)
    .bind(&capture)
    .bind(&digest)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(upload) = held {
        let row = sqlx::query(UPLOADS)
            .bind(id)
            .bind(Some(&capture))
            .bind(Some(upload))
            .fetch_one(&mut *tx)
            .await?;
        return Ok((StatusCode::OK, Json(view(&row)?)));
    }
    let counts = sqlx::query(
        "SELECT COUNT(*) AS uploads,
                COALESCE(MAX(upload) FILTER (WHERE capture = $2), 0)::smallint AS last
         FROM photo WHERE visit_id = $1",
    )
    .bind(id)
    .bind(&capture)
    .fetch_one(&mut *tx)
    .await?;
    if counts.try_get::<i64, _>("uploads")? >= most {
        return Err(limit(Limit::PhotosPerVisit));
    }
    let upload = counts.try_get::<i16, _>("last")?.saturating_add(1);
    sqlx::query(
        "INSERT INTO photo (id, visit_id, capture, digest, bytes, width, height, sharpness,
                            brightness, threshold, upload, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(Uuid::now_v7())
    .bind(id)
    .bind(&capture)
    .bind(&digest)
    .bind(size)
    .bind(i32::from(frame.width))
    .bind(i32::from(frame.height))
    .bind(i32::try_from(measure.sharpness).unwrap_or(i32::MAX))
    .bind(i16::from(measure.brightness))
    .bind(i32::try_from(threshold).unwrap_or(i32::MAX))
    .bind(upload)
    .bind(state.clock.now())
    .execute(&mut *tx)
    .await?;
    let row = sqlx::query(UPLOADS)
        .bind(id)
        .bind(Some(&capture))
        .bind(Some(upload))
        .fetch_one(&mut *tx)
        .await?;
    let photo = view(&row)?;
    lock_blob(&mut tx, &digest).await?;
    // The file is written before the row counts: a row never names a missing file.
    let store = state.blobs.clone();
    tokio::task::spawn_blocking(move || store.put(&stripped))
        .await
        .map_err(|_| Problem::internal())?
        .map_err(|error| {
            tracing::error!(kind = %error.kind(), "a photo could not be stored");
            Problem::internal()
        })?;
    tx.commit().await?;
    tracing::info!(
        visit_id = %id,
        upload,
        sharpness = measure.sharpness,
        threshold,
        "photo stored"
    );
    Ok((StatusCode::CREATED, Json(photo)))
}

/// The width a query asks for: the original's, or the rendition's.
fn width_of(query: &api::PhotoQuery) -> ApiResult<Option<u32>> {
    match query.w {
        None => Ok(None),
        Some(RENDITION_WIDTH) => Ok(Some(RENDITION_WIDTH)),
        Some(_) => Err(Problem::invalid(explain::photo_width_unknown(
            RENDITION_WIDTH,
        ))),
    }
}

/// `bytes` at `width` pixels wide with the side ratio kept, encoded again; `None`
/// for a picture the decoder refuses. The stored bytes passed every check of an
/// upload, so this is the decoder's second reading of the same file.
fn shrink(bytes: &[u8], width: u32) -> Option<Vec<u8>> {
    let frame = jpeg::frame(bytes).ok()?;
    let (from_w, from_h) = (usize::from(frame.width), usize::from(frame.height));
    let options = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(from_w)
        .set_max_height(from_h)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgb = decoder.decode().ok()?;
    if decoder.dimensions()? != (from_w, from_h) || rgb.len() != from_w * from_h * 3 {
        return None;
    }
    let to_w = usize::try_from(width).ok()?;
    let to_h = ((from_h * to_w + from_w / 2) / from_w).max(1);
    // Each pixel is the mean of the pixels it covers: no float, no ringing.
    let mut out = Vec::with_capacity(to_w * to_h * 3);
    for y in 0..to_h {
        let (top, bottom) = (
            y * from_h / to_h,
            ((y + 1) * from_h / to_h).max(y * from_h / to_h + 1),
        );
        for x in 0..to_w {
            let (left, right) = (
                x * from_w / to_w,
                ((x + 1) * from_w / to_w).max(x * from_w / to_w + 1),
            );
            let mut sum = [0_u32; 3];
            for row in top..bottom {
                for pixel in
                    rgb[(row * from_w + left) * 3..(row * from_w + right) * 3].chunks_exact(3)
                {
                    for (total, value) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(*value);
                    }
                }
            }
            let count = u32::try_from((bottom - top) * (right - left)).ok()?;
            out.extend(
                sum.map(|total| u8::try_from((total + count / 2) / count).unwrap_or(u8::MAX)),
            );
        }
    }
    let mut encoded = Vec::new();
    jpeg_encoder::Encoder::new(&mut encoded, RENDITION_QUALITY)
        .encode(
            &out,
            u16::try_from(to_w).ok()?,
            u16::try_from(to_h).ok()?,
            jpeg_encoder::ColorType::Rgb,
        )
        .ok()?;
    Some(encoded)
}

/// The bytes to answer for `digest` at `width`: the original, or its rendition,
/// made once and kept beside it under the lock its clean-up takes.
async fn picture(state: &AppState, digest: &str, width: Option<u32>) -> ApiResult<Vec<u8>> {
    let store = state.blobs.clone();
    let name = digest.to_owned();
    let wanted = width.is_some();
    let (original, kept) = tokio::task::spawn_blocking(move || {
        let kept = if wanted {
            store.get_variant(&name, RENDITION)
        } else {
            None
        };
        // The original is read only when nothing kept answers.
        let original = if kept.is_none() {
            store.get(&name)
        } else {
            None
        };
        (original, kept)
    })
    .await
    .map_err(|_| Problem::internal())?;
    if let Some(kept) = kept {
        return Ok(kept);
    }
    let original = original.ok_or_else(Problem::not_found)?;
    let Some(width) = width else {
        return Ok(original);
    };
    let narrow = jpeg::frame(&original).is_ok_and(|frame| u32::from(frame.width) <= width);
    if narrow {
        return Ok(original);
    }
    let made = {
        let _decoding = state.decodes.acquire().await;
        tokio::task::spawn_blocking(move || shrink(&original, width).map(|small| (original, small)))
            .await
            .map_err(|_| Problem::internal())?
    };
    let Some((original, small)) = made else {
        tracing::error!(digest, "a stored photo could not be made smaller");
        return Err(Problem::internal());
    };
    let mut tx = tx::begin(&state.pool).await?;
    lock_blob(&mut tx, digest).await?;
    let held: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM photo WHERE digest = $1)")
        .bind(digest)
        .fetch_one(&mut *tx)
        .await?;
    if held {
        let (store, name, bytes) = (state.blobs.clone(), digest.to_owned(), small.clone());
        let kept = tokio::task::spawn_blocking(move || store.put_variant(&name, RENDITION, &bytes))
            .await
            .map_err(|_| Problem::internal())?;
        // Not kept is made again next time; the answer does not depend on it.
        if let Err(error) = kept {
            tracing::error!(kind = %error.kind(), "a photo's rendition could not be stored");
        }
    }
    tx.commit().await?;
    drop(original);
    Ok(small)
}

/// A stored photo as its answer: a picture and nothing else, whatever its bytes
/// hold. The store hashes it again, so a file that changed on disk is not served.
async fn serve(state: &AppState, digest: String, width: Option<u32>) -> ApiResult<Response> {
    let bytes = picture(state, &digest, width).await?;
    let hex = blobs::hex_of(&digest).ok_or_else(Problem::not_found)?;
    let disposition = match width {
        Some(width) => format!("inline; filename=\"{}-{width}.jpg\"", &hex[..12]),
        None => format!("inline; filename=\"{}.jpg\"", &hex[..12]),
    };
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

/// The digest of an address, if it has the form of one; nothing else reaches a
/// query or the store.
fn well_formed(digest: &str) -> ApiResult<&str> {
    blobs::hex_of(digest)
        .map(|_| digest)
        .ok_or_else(Problem::not_found)
}

/// Reads a photo of a job's visits.
#[utoipa::path(
    get, path = "/api/v1/jobs/{id}/photos/{digest}", operation_id = "job_photo", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job."), ("digest" = String, Path, description = "`sha256:` and 64 lower-case hex digits; anything else leads nowhere."), api::PhotoQuery),
    responses(
        (status = 200, description = "The stored bytes, with `X-Content-Type-Options: nosniff`, `Content-Security-Policy: default-src 'none'; sandbox`, `Cache-Control: private, no-store` and an inline `Content-Disposition`. A screen fetches them with its credential and shows them from a blob address. With `w=480` the picture is 480 pixels wide, made from the stored one.", body = api::Jpeg, content_type = "image/jpeg"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn job_photo(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiIdAnd(id, digest): ApiIdAnd,
    ApiQuery(query): ApiQuery<api::PhotoQuery>,
) -> ApiResult<Response> {
    let digest = well_formed(&digest)?;
    let width = width_of(&query)?;
    // What a closed visit kept is evidence; an open visit's photos are its Monteur's.
    let found: Option<String> = sqlx::query_scalar(
        "SELECT p.digest FROM photo p JOIN visit v ON v.id = p.visit_id
         WHERE v.job_id = $1 AND p.digest = $2 AND v.state <> 'open' LIMIT 1",
    )
    .bind(id)
    .bind(digest)
    .fetch_optional(&state.pool)
    .await?;
    serve(&state, found.ok_or_else(Problem::not_found)?, width).await
}

/// Reads a photo of a visit to one of the firm's jobs.
#[utoipa::path(
    get, path = "/api/v1/firm/jobs/{id}/photos/{digest}", operation_id = "firm_job_photo", tag = "firm",
    params(("id" = Uuid, Path, description = "The job."), ("digest" = String, Path, description = "`sha256:` and 64 lower-case hex digits; anything else leads nowhere."), api::PhotoQuery),
    responses(
        (status = 200, description = "The stored bytes, with `X-Content-Type-Options: nosniff`, `Content-Security-Policy: default-src 'none'; sandbox`, `Cache-Control: private, no-store` and an inline `Content-Disposition`. A screen fetches them with its credential and shows them from a blob address. With `w=480` the picture is 480 pixels wide, made from the stored one.", body = api::Jpeg, content_type = "image/jpeg"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_job_photo(
    State(state): State<AppState>,
    office: FirmOffice,
    ApiIdAnd(id, digest): ApiIdAnd,
    ApiQuery(query): ApiQuery<api::PhotoQuery>,
) -> ApiResult<Response> {
    let digest = well_formed(&digest)?;
    let width = width_of(&query)?;
    let found: Option<String> = sqlx::query_scalar(
        "SELECT p.digest FROM photo p JOIN visit v ON v.id = p.visit_id
         JOIN job j ON j.id = v.job_id
         WHERE j.id = $1 AND j.firm = $2
           AND (j.state = 'placed' OR (j.state IN ('submitted', 'failed', 'accepted', 'settled') AND j.ended_at > $4))
           AND p.digest = $3 AND v.state <> 'open' LIMIT 1",
    )
    .bind(id)
    .bind(&office.firm)
    .bind(digest)
    .bind(state.clock.now() - crate::firm::SHOWN_AFTER_END)
    .fetch_optional(&state.pool)
    .await?;
    serve(&state, found.ok_or_else(Problem::not_found)?, width).await
}

/// Reads a photo of his open visit.
#[utoipa::path(
    get, path = "/api/v1/field/visits/{id}/photos/{photo}", operation_id = "field_photo", tag = "field",
    params(("id" = Uuid, Path, description = "His open visit."), ("photo" = String, Path, description = "The digest an upload answered with: `sha256:` and 64 lower-case hex digits."), api::PhotoQuery),
    responses(
        (status = 200, description = "The stored bytes, with `X-Content-Type-Options: nosniff`, `Content-Security-Policy: default-src 'none'; sandbox`, `Cache-Control: private, no-store` and an inline `Content-Disposition`. A screen fetches them with its credential and shows them from a blob address. With `w=480` the picture is 480 pixels wide, made from the stored one.", body = api::Jpeg, content_type = "image/jpeg"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn field_photo(
    State(state): State<AppState>,
    who: FieldApp,
    ApiIdAnd(id, digest): ApiIdAnd,
    ApiQuery(query): ApiQuery<api::PhotoQuery>,
) -> ApiResult<Response> {
    let digest = well_formed(&digest)?;
    let width = width_of(&query)?;
    let found: Option<String> = sqlx::query_scalar(
        "SELECT p.digest FROM photo p JOIN visit v ON v.id = p.visit_id
         WHERE v.id = $1 AND v.monteur_id = $2 AND v.state = 'open' AND p.digest = $3 LIMIT 1",
    )
    .bind(id)
    .bind(who.monteur_id)
    .bind(digest)
    .fetch_optional(&state.pool)
    .await?;
    serve(&state, found.ok_or_else(Problem::not_found)?, width).await
}
