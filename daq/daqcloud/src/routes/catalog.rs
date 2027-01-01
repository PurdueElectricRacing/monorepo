use crate::{error, state};

pub async fn get_catalog(
    axum::extract::State(app_state): axum::extract::State<state::AppState>,
) -> Result<axum::Json<daqcore::catalog::CatalogSnapshot>, error::ApiError> {
    let snapshot = tokio::task::spawn_blocking(move || app_state.db().load_catalog_snapshot())
        .await
        .map_err(|err| error::ApiError::Internal(format!("catalog task failed: {err}")))?
        .map_err(|err| error::ApiError::Internal(err.to_string()))?;

    Ok(axum::Json(snapshot))
}
