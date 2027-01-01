#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    NotFound(String),
    TooManyRequests { retry_after_secs: u64 },
    Internal(String),
}

#[derive(serde::Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        match self {
            Self::BadRequest(msg) => (
                http::StatusCode::BAD_REQUEST,
                axum::Json(ErrorBody { error: &msg }),
            )
                .into_response(),
            Self::NotFound(msg) => (
                http::StatusCode::NOT_FOUND,
                axum::Json(ErrorBody { error: &msg }),
            )
                .into_response(),
            Self::TooManyRequests { retry_after_secs } => (
                http::StatusCode::TOO_MANY_REQUESTS,
                [(http::header::RETRY_AFTER, retry_after_secs.to_string())],
                axum::Json(ErrorBody {
                    error: "rate limit exceeded",
                }),
            )
                .into_response(),
            Self::Internal(msg) => {
                // Keep internal storage and filesystem details out of HTTP responses.
                log::error!("daqcloud internal error: {msg}");
                (
                    http::StatusCode::INTERNAL_SERVER_ERROR,
                    axum::Json(ErrorBody {
                        error: "internal server error",
                    }),
                )
                    .into_response()
            }
        }
    }
}
