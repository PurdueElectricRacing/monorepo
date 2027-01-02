use std::num;

#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    NotFound(String),
    TooManyRequests { retry_after_secs: num::NonZeroU64 },
    Internal(String),
}

#[derive(serde::Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        let (status, retry_after, message) = match self {
            Self::BadRequest(msg) => (http::StatusCode::BAD_REQUEST, None, msg),
            Self::NotFound(msg) => (http::StatusCode::NOT_FOUND, None, msg),
            Self::TooManyRequests { retry_after_secs } => (
                http::StatusCode::TOO_MANY_REQUESTS,
                Some(retry_after_secs),
                "rate limit exceeded".to_owned(),
            ),
            Self::Internal(msg) => {
                // Keep internal storage and filesystem details out of HTTP responses.
                log::error!("daqcloud internal error: {msg}");
                (
                    http::StatusCode::INTERNAL_SERVER_ERROR,
                    None,
                    "internal server error".to_owned(),
                )
            }
        };

        let mut response = (status, axum::Json(ErrorBody { error: &message })).into_response();
        if let Some(secs) = retry_after {
            response.headers_mut().insert(
                http::header::RETRY_AFTER,
                http::HeaderValue::from(secs.get()),
            );
        }
        response
    }
}
