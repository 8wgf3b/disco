//! Uniform API error response type.
//!
//! Implements the single error shape required by PHASE8A-HTTP.md §6:
//! ```json
//! { "error": { "code": "invalid_request", "message": "human readable",
//!              "details": [ { "path": "/embeds/0/title", "problem": "longer than 256 characters" } ] },
//!   "request_id": "…" }
//! ```

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use disco_core::{AppError, ValidationErrors};
use serde::Serialize;

/// A single validation error detail within `details`.
#[derive(Debug, Serialize)]
pub struct ErrorDetail {
    pub path: String,
    pub problem: String,
}

/// The inner error object.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<ErrorDetail>,
}

/// Uniform API error response container.
#[derive(Debug, Serialize)]
pub struct ApiError {
    #[serde(skip)]
    pub status: StatusCode,
    pub error: ErrorBody,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip)]
    pub retry_after_secs: Option<u32>,
}

impl ApiError {
    /// Create a new API error.
    pub fn new(
        status: StatusCode,
        code: &'static str,
        message: impl Into<String>,
        details: Vec<ErrorDetail>,
    ) -> Self {
        Self {
            status,
            error: ErrorBody {
                code,
                message: message.into(),
                details,
            },
            request_id: None,
            retry_after_secs: None,
        }
    }

    /// Attach a request ID to the error response.
    pub fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    /// Attach a Retry-After header value (seconds) for 429/503 responses.
    pub fn with_retry_after(mut self, secs: u32) -> Self {
        self.retry_after_secs = Some(secs);
        self
    }

    // --- Status-specific constructors per PHASE8A §6 ---

    pub fn invalid_request(message: impl Into<String>, details: Vec<ErrorDetail>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message, details)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message, vec![])
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message, vec![])
    }

    pub fn unknown_channel(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "unknown_channel", message, vec![])
    }

    /// 404 — unknown route (not a channel; no handler matched this URL).
    pub fn unknown_route(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "unknown_route", message, vec![])
    }

    pub fn idempotency_conflict(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "idempotency_conflict",
            message,
            vec![],
        )
    }

    pub fn payload_too_large(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            message,
            vec![],
        )
    }

    pub fn rate_limited(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            message,
            vec![],
        )
    }

    pub fn delivery_failed(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, "delivery_failed", message, vec![])
    }

    pub fn queue_full(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "queue_full",
            message,
            vec![],
        )
        .with_retry_after(2)
    }

    pub fn delivery_timeout(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::GATEWAY_TIMEOUT,
            "delivery_timeout",
            message,
            vec![],
        )
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            message,
            vec![],
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let retry_after = self.retry_after_secs;
        let mut response = (self.status, Json(self)).into_response();
        if let Some(secs) = retry_after {
            response.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from(secs),
            );
        }
        response
    }
}

// --- Conversions from core error types ---

impl From<ValidationErrors> for ApiError {
    fn from(ve: ValidationErrors) -> Self {
        let details = ve
            .into_errors()
            .into_iter()
            .map(|e| ErrorDetail {
                path: e.pointer,
                problem: e.message,
            })
            .collect();
        Self::invalid_request("request validation failed", details)
    }
}

impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        match err {
            AppError::OutboxClosed => Self::queue_full("outbox queue is full or closed"),
            other => {
                // Log internal/unexpected errors, but never leak cause to client
                tracing::error!(error = %other, "internal server error");
                Self::internal("internal server error")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_api_error_serialization() {
        let err = ApiError::invalid_request(
            "validation failed",
            vec![ErrorDetail {
                path: "/content".into(),
                problem: "too long".into(),
            }],
        )
        .with_request_id("req-123");

        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["error"]["code"], "invalid_request");
        assert_eq!(json["error"]["message"], "validation failed");
        assert_eq!(json["error"]["details"][0]["path"], "/content");
        assert_eq!(json["error"]["details"][0]["problem"], "too long");
        assert_eq!(json["request_id"], "req-123");
    }

    #[test]
    fn test_validation_errors_conversion() {
        let mut ve = ValidationErrors::new();
        ve.push("/embeds/0/title", "exceeds 256 chars");

        let api_err = ApiError::from(ve);
        assert_eq!(api_err.status, StatusCode::BAD_REQUEST);
        assert_eq!(api_err.error.code, "invalid_request");
        assert_eq!(api_err.error.details.len(), 1);
        assert_eq!(api_err.error.details[0].path, "/embeds/0/title");
        assert_eq!(api_err.error.details[0].problem, "exceeds 256 chars");
    }

    #[test]
    fn test_app_error_conversion() {
        let err = AppError::OutboxClosed;
        let api_err = ApiError::from(err);
        assert_eq!(api_err.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(api_err.error.code, "queue_full");
    }
}
