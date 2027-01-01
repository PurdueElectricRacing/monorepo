mod catalog;
mod superdbcs;
mod tiles;

use crate::{error, rate_limit, state};
use std::path;

pub fn router(
    app_state: state::AppState,
    rate_limit_cfg: rate_limit::RateLimitConfig,
    static_dir: Option<&path::Path>,
) -> axum::Router {
    let limiter = rate_limit::RateLimiter::new(rate_limit_cfg);
    let api = axum::Router::new()
        .route("/catalog", axum::routing::get(catalog::get_catalog))
        .route(
            "/partitions/{id}/series",
            axum::routing::get(tiles::get_series),
        )
        .route(
            "/superdbcs/{sha256}",
            axum::routing::get(superdbcs::get_superdbc),
        )
        .fallback(api_not_found)
        .layer(axum::middleware::from_fn_with_state(
            limiter,
            rate_limit::middleware,
        ));

    let mut app = axum::Router::new()
        .route("/healthz", axum::routing::get(healthz))
        .nest("/api", api)
        .with_state(app_state);

    if let Some(dir) = static_dir {
        let files = tower_http::services::ServeDir::new(dir)
            .fallback(tower_http::services::ServeFile::new(dir.join("index.html")));
        app = app.fallback_service(files);
    }

    app.layer(tower_http::compression::CompressionLayer::new().gzip(true))
}

async fn run_blocking<T, F>(work: F) -> Result<T, error::ApiError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, error::ApiError> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| error::ApiError::Internal(format!("blocking task failed: {err}")))?
}

async fn healthz() -> &'static str {
    "ok\n"
}

async fn api_not_found() -> error::ApiError {
    error::ApiError::NotFound("endpoint not found".to_owned())
}
