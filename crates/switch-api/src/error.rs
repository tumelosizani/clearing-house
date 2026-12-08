use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use iso20022_codec::CodecError;
use serde::Serialize;
use switch_app::AppError;
use thiserror::Error;

use crate::security::SecurityError;

/// Centralized HTTP error type for `switch-api` handlers.
///
/// Maps [`AppError`], codec, and TLS errors to consistent HTTP status codes
/// and `application/problem+json` responses while keeping internal failure
/// details out of `500` responses.
#[derive(Debug, Error)]
#[error(transparent)]
pub(crate) struct ApiError(#[from] AppError);

#[derive(Serialize)]
struct ProblemDetails<'a> {
    status: u16,
    code: &'a str,
    detail: &'a str,
}

impl ApiError {
    fn status_and_code(&self) -> (StatusCode, &'static str, &str) {
        match &self.0 {
            AppError::UnsupportedMediaType(msg) => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                msg.as_str(),
            ),
            AppError::Unauthorized(msg) => (StatusCode::UNAUTHORIZED, "unauthorized", msg.as_str()),
            AppError::Forbidden(msg) => (StatusCode::FORBIDDEN, "forbidden", *msg),
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, "bad_request", msg.as_str()),
            AppError::NotFound(msg) => (StatusCode::NOT_FOUND, "not_found", msg.as_str()),
            AppError::Conflict(msg) => (StatusCode::CONFLICT, "conflict", msg.as_str()),
            AppError::UnprocessableEntity(msg) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "unprocessable_entity",
                msg.as_str(),
            ),
            AppError::ArchiveUnavailable(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "archive_unavailable",
                "Archive unavailable",
            ),
            AppError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "clearing_unavailable",
                "Clearing unavailable",
            ),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, detail) = self.status_and_code();
        if status.is_server_error() {
            tracing::error!(%code, error = %self, "request failed with internal error");
        }
        let body = ProblemDetails {
            status: status.as_u16(),
            code,
            detail,
        };
        (
            status,
            [(header::CONTENT_TYPE, "application/problem+json")],
            Json(body),
        )
            .into_response()
    }
}

impl From<CodecError> for ApiError {
    fn from(err: CodecError) -> Self {
        Self(AppError::from(err))
    }
}

impl From<SecurityError> for ApiError {
    fn from(err: SecurityError) -> Self {
        Self(AppError::Internal(err.to_string()))
    }
}
