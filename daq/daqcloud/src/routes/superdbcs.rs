use crate::{consts, error, state};
use std::io;

pub async fn get_superdbc(
    axum::extract::State(app_state): axum::extract::State<state::AppState>,
    axum::extract::Path(sha256): axum::extract::Path<String>,
) -> Result<impl axum::response::IntoResponse, error::ApiError> {
    let bytes = tokio::task::spawn_blocking(move || {
        app_state
            .superdbcs()
            .load_bytes(&sha256)
            .map_err(|err| match err {
                daqstore::superdbc_archive::ArchiveError::InvalidHash(hash) => {
                    error::ApiError::BadRequest(format!("invalid superdbc sha256 {hash:?}"))
                }
                daqstore::superdbc_archive::ArchiveError::Io(io_err)
                    if io_err.kind() == io::ErrorKind::NotFound =>
                {
                    error::ApiError::NotFound(format!("superdbc {sha256:?} not found"))
                }
                other => error::ApiError::Internal(other.to_string()),
            })
    })
    .await
    .map_err(|err| error::ApiError::Internal(format!("superdbc task failed: {err}")))??;

    let headers = [
        (http::header::CONTENT_TYPE, "application/json"),
        (http::header::CACHE_CONTROL, consts::IMMUTABLE_CACHE_CONTROL),
    ];
    Ok((headers, bytes))
}
