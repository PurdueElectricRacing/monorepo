mod catalog;
mod superdbcs;
mod tiles;

use crate::{error, rate_limit, state, static_files};
use std::path;

pub struct RouterConfig<'a> {
    pub rate_limit: rate_limit::RateLimitConfig,
    pub static_dir: Option<&'a path::Path>,
}

pub fn router(app_state: state::AppState, config: RouterConfig<'_>) -> axum::Router {
    let limiter = rate_limit::RateLimiter::new(config.rate_limit);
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

    if let Some(dir) = config.static_dir {
        app = static_files::mount(app, dir);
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
