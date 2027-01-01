use crate::{error, routes, state};

pub async fn get_catalog(
    axum::extract::State(app_state): axum::extract::State<state::AppState>,
) -> Result<axum::Json<daqcore::catalog::CatalogSnapshot>, error::ApiError> {
    let snapshot = routes::run_blocking(move || {
        app_state
            .db
            .load_catalog_snapshot()
            .map_err(|err| error::ApiError::Internal(err.to_string()))
    })
    .await?;

    Ok(axum::Json(snapshot))
}
