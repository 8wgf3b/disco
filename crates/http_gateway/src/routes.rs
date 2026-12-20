//! HTTP routes for the Discord send gateway.
//!
//! Route handlers for POST /messages and GET /v1/health.

use axum::{
    Router,
    routing::{get, post},
};
use tower_http::trace::TraceLayer;

use crate::Gateway;

/// Create the HTTP router with all routes.
///
/// # Why this design
/// - Axum's `Router` is composable: we add routes incrementally
/// - `TraceLayer` from tower-http provides structured logging
/// - Handlers don't need to know about `Gateway` internals (yet)
pub fn create_router(gateway: Gateway) -> Router {
    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/messages", post(messages_handler))
        .with_state(gateway)
        .layer(TraceLayer::new_for_http())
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
