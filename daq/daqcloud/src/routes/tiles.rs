use crate::{consts, error, state};

#[derive(serde::Deserialize)]
pub struct SeriesQuery {
    signal: String,
    lod: String,
}

pub async fn get_series(
    axum::extract::State(app_state): axum::extract::State<state::AppState>,
    axum::extract::Path(partition_id): axum::extract::Path<String>,
    axum::extract::Query(query): axum::extract::Query<SeriesQuery>,
) -> Result<impl axum::response::IntoResponse, error::ApiError> {
    let signal = query.signal.trim().to_owned();
    if signal.is_empty() {
        return Err(error::ApiError::BadRequest(
            "signal query parameter must not be empty".to_owned(),
        ));
    }

    let tier = daqcore::series::LodTier::parse(&query.lod).ok_or_else(|| {
        error::ApiError::BadRequest(format!(
            "invalid lod {:?}; expected 1hz, 10hz, full_res, or discrete",
            query.lod
        ))
    })?;

    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, error::ApiError> {
        let reader = app_state.partition_reader(&partition_id)?;
        let series = reader
            .read_signal(&signal, tier, None)
            .map_err(|err| error::ApiError::Internal(err.to_string()))?;
        series
            .to_postcard_bytes()
            .map_err(|err| error::ApiError::Internal(format!("postcard encode failed: {err}")))
    })
    .await
    .map_err(|err| error::ApiError::Internal(format!("tile task failed: {err}")))??;

    let headers = [
        (http::header::CONTENT_TYPE, "application/octet-stream"),
        (http::header::CACHE_CONTROL, consts::IMMUTABLE_CACHE_CONTROL),
    ];
    Ok((headers, bytes))
}
