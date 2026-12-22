//! Custom JSON extractor that always fails with our standard error envelope
//! instead of axum's default rejection shape (PHASE8A-HTTP.md §6, §7.3).
//!
//! Behaviours:
//! - body over `server.body_limit_bytes` → 413 `payload_too_large`
//! - malformed JSON or wrong shape       → 400 `invalid_request`
//! - every rejection carries the `request_id` echoed in the `x-request-id` header

use axum::{
    async_trait,
    body::{Body, to_bytes},
    extract::FromRequest,
    http::Request,
};
use serde::de::DeserializeOwned;
use tower_http::request_id::RequestId;

use crate::{Gateway, error::ApiError};

/// A `Json`-style extractor whose rejection is [`ApiError`], so even
/// malformed JSON returns the gateway's standard error shape.
pub struct ApiJson<T>(pub T);

#[async_trait]
impl<T: DeserializeOwned> FromRequest<Gateway> for ApiJson<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request<Body>, state: &Gateway) -> Result<Self, Self::Rejection> {
        // `SetRequestIdLayer` (outermost layer in `create_router`) guarantees
        // the `RequestId` extension. Capture it before the request is moved
        // by `into_body`.
        let request_id = req
            .extensions()
            .get::<RequestId>()
            .and_then(|id| id.header_value().to_str().ok())
            .map(str::to_owned);

        // Attach the request id to any rejection, mirroring `not_found_handler`.
        let attach = |err: ApiError| match request_id {
            Some(id) => err.with_request_id(id),
            None => err,
        };

        // 1. Enforce the operator-configured body ceiling → 413.
        let bytes = match to_bytes(req.into_body(), state.body_limit_bytes()).await {
            Ok(bytes) => bytes,
            Err(_) => {
                return Err(attach(ApiError::payload_too_large(
                    "request body exceeds the configured limit",
                )));
            }
        };

        // 2. Parse + deserialize into `T` → 400. serde's error message
        // includes the location, so the caller knows what to fix.
        let value = serde_json::from_slice::<T>(&bytes).map_err(|e| {
            attach(ApiError::invalid_request(
                format!("invalid JSON body: {e}"),
                vec![],
            ))
        })?;

        Ok(Self(value))
    }
}
