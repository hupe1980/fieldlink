//! A stored photo that changed on disk: it is not served, and the log says which.
//!
//! Alone in its file: the store reads on the blocking pool, so the log is captured
//! by the process's subscriber, which no other test may share.

mod common;

use axum::http::StatusCode;
use common::ctx;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Lines {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

#[tokio::test]
async fn a_file_that_no_longer_matches_its_digest_is_logged_with_the_digest() {
    let Some(ctx) = ctx().await else { return };
    let logs = Lines::default();
    let sink = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || sink.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    ctx.taken_sample().await;
    let (key, monteur, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let job: Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-4712'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    ctx.assign(monteur, &[job], "2026-11-19").await;
    let visit = ctx.start(&key, job).await;
    let digest = ctx
        .stored_photo(&key, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let path = format!("/api/v1/einsatz/visits/{visit}/photos/{digest}");
    assert_eq!(
        ctx.with(&key, "GET", &path, None).await.status,
        StatusCode::OK
    );
    assert!(!logs.text().contains("does not match its digest"));

    let hex = digest.strip_prefix("sha256:").unwrap();
    let file = ctx.state.config.blob_dir.join(&hex[..2]).join(hex);
    let mut changed = std::fs::read(&file).unwrap();
    let last = changed.len() - 3;
    changed[last] ^= 0x55;
    std::fs::write(&file, changed).unwrap();
    let gone = ctx.with(&key, "GET", &path, None).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    let line = logs
        .text()
        .lines()
        .find(|line| line.contains("a stored file does not match its digest"))
        .map(str::to_owned)
        .expect("the changed file is logged");
    assert!(line.contains(&digest) && line.contains("ERROR"), "{line}");
    ctx.close().await;
}
