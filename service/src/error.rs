//! The one API error type. Bodies are always `{"error": "...", "code": "..."}`
//! with generic text; details go to the log only. See docs/api.md.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

#[derive(Debug)]
pub enum AppError {
    Unauthenticated,
    Forbidden,
    NotFound,
    BadRequest,
    /// Carries a detail for the log. It is never sent to the client.
    Internal(String),
}

impl AppError {
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        AppError::Internal(detail.to_string())
    }
}

/// Generic (code, message) for a status. The only text clients ever see.
pub fn generic_for(status: StatusCode) -> (&'static str, &'static str) {
    match status.as_u16() {
        400 => ("bad_request", "The request could not be understood."),
        401 => ("unauthenticated", "Authentication is required."),
        403 => ("forbidden", "You do not have access to this."),
        404 => ("not_found", "Not found."),
        405 => ("method_not_allowed", "Method not allowed."),
        413 => ("payload_too_large", "The request is too large."),
        415 | 422 => ("bad_request", "The request could not be understood."),
        429 => ("rate_limited", "Too many requests."),
        s if s >= 500 => ("internal", "Something went wrong."),
        _ => ("bad_request", "The request could not be understood."),
    }
}

pub fn error_response(status: StatusCode) -> Response {
    let (code, message) = generic_for(status);
    let body = format!(r#"{{"error":"{message}","code":"{code}"}}"#);
    let mut res = Response::new(axum::body::Body::from(body));
    *res.status_mut() = status;
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match &self {
            AppError::Unauthenticated => StatusCode::UNAUTHORIZED,
            AppError::Forbidden => StatusCode::FORBIDDEN,
            AppError::NotFound => StatusCode::NOT_FOUND,
            AppError::BadRequest => StatusCode::BAD_REQUEST,
            AppError::Internal(detail) => {
                tracing::error!(detail = %detail, "internal error");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        error_response(status)
    }
}
