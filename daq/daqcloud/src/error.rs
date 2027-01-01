#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    NotFound(String),
    Internal(String),
}

#[derive(serde::Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        let (status, message) = match self {
            Self::BadRequest(msg) => (http::StatusCode::BAD_REQUEST, msg),
            Self::NotFound(msg) => (http::StatusCode::NOT_FOUND, msg),
            Self::Internal(msg) => {
                // Keep internal storage and filesystem details out of HTTP responses.
                log::error!("daqcloud internal error: {msg}");
                (
                    http::StatusCode::INTERNAL_SERVER_ERROR,
                    "internal server error".to_owned(),
                )
            }
        };
        (status, axum::Json(ErrorBody { error: &message })).into_response()
    }
}
