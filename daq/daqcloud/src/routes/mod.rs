mod catalog;
mod superdbcs;
mod tiles;

use crate::{error, state};

pub fn router(app_state: state::AppState) -> axum::Router {
    let api_v1 = axum::Router::new()
        .route("/catalog", axum::routing::get(catalog::get_catalog))
        .route(
            "/partitions/{id}/series",
            axum::routing::get(tiles::get_series),
        )
        .route(
            "/superdbcs/{sha256}",
            axum::routing::get(superdbcs::get_superdbc),
        );

    let api = axum::Router::new()
        .nest("/v1", api_v1)
        .fallback(api_not_found);

    axum::Router::new()
        .route("/healthz", axum::routing::get(healthz))
        .nest("/api", api)
        .with_state(app_state)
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
