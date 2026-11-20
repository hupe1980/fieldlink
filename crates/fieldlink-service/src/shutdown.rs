//! Draining when asked to stop.

/// Resolves on Ctrl-C or `SIGTERM`; hand it to `axum::serve(..).with_graceful_shutdown`.
pub async fn drained() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => tracing::error!(%error, "cannot listen for SIGTERM"),
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = interrupt => tracing::info!("interrupted; draining"),
        () = terminate => tracing::info!("terminating; draining"),
    }
}
