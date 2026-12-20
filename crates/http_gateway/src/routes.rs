//! HTTP routes for the Discord send gateway.
//!
//! Route handlers for POST /messages and GET /v1/health.

use axum::{
    Router,
    http::HeaderName,
    routing::{get, post},
};
use tower_http::{
    request_id::{MakeRequestId, PropagateRequestIdLayer, RequestId, SetRequestIdLayer},
    trace::TraceLayer,
};

use crate::Gateway;

/// Create the HTTP router with all routes.
///
/// # Why this design
/// - Axum's `Router` is composable: we add routes incrementally
/// - `TraceLayer` from tower-http provides structured logging
/// - `SetRequestIdLayer` generates X-Request-Id for every request
/// - `PropagateRequestIdLayer` sends request-id back in response headers
/// - Handlers don't need to know about `Gateway` internals (yet)
pub fn create_router(gateway: Gateway) -> Router {
    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/messages", post(messages_handler))
        .with_state(gateway)
        .layer(SetRequestIdLayer::x_request_id(GenerateRequestId))
        .layer(TraceLayer::new_for_http())
        .layer(PropagateRequestIdLayer::new(HeaderName::from_static(
            "x-request-id",
        )))
}

/// Generates request IDs using UUID v4.
///
/// This implements `MakeRequestId` to provide custom request ID generation.
/// The generated IDs are used by `SetRequestIdLayer` to add `X-Request-Id` headers.
#[derive(Clone, Default)]
pub struct GenerateRequestId;

impl MakeRequestId for GenerateRequestId {
    fn make_request_id<B>(&mut self, _request: &axum::http::Request<B>) -> Option<RequestId> {
        let id = uuid::Uuid::new_v4();
        // Parse the UUID string into a HeaderValue
        Some(RequestId::new(id.to_string().parse().ok()?))
    }
}

/// Health check endpoint.
///
/// Returns 200 OK with status "ok" for load balancers and monitoring.
async fn health_handler() -> &'static str {
    "ok"
}

/// Placeholder for messages endpoint.
///
/// Receives validated `disco_core::OutgoingMessage`, queues for delivery.
/// Returns 202 Accepted (queued) or 200 OK (idempotent replay).
///
/// TODO: M3f+ will add ApiJson extractor and proper auth.
async fn messages_handler() -> &'static str {
    "messages endpoint - placeholder"
}
