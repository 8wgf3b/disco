//! HTTP routes for the Discord send gateway.
//!
//! Route handlers for POST /messages and GET /v1/health.

use axum::{
    Router,
    extract::{DefaultBodyLimit, Extension},
    http::{HeaderName, StatusCode},
    routing::{get, post},
};
use disco_core::message::RawMessage;
use tower_http::{
    request_id::{MakeRequestId, PropagateRequestIdLayer, RequestId, SetRequestIdLayer},
    trace::TraceLayer,
};

use crate::{ApiJson, Gateway, auth::AuthedClient, error::ApiError};

/// Create the HTTP router with all routes.
///
/// # Why this design
/// - Axum's `Router` is composable: we add routes incrementally
/// - `TraceLayer` from tower-http provides structured logging
/// - `SetRequestIdLayer` generates X-Request-Id for every request
/// - `PropagateRequestIdLayer` sends request-id back in response headers
/// - `DefaultBodyLimit` caps request bodies at the configured limit (M3d)
/// - Handlers don't need to know about `Gateway` internals (yet)
pub fn create_router(gateway: Gateway) -> Router {
    // Read before `with_state` consumes the gateway.
    let body_limit = gateway.body_limit_bytes();
    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/messages", post(messages_handler))
        .fallback(not_found_handler)
        .with_state(gateway)
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(PropagateRequestIdLayer::new(HeaderName::from_static(
            "x-request-id",
        )))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &axum::http::Request<_>| {
                    let request_id = request
                        .extensions()
                        .get::<RequestId>()
                        .map(|id| id.header_value().to_str().unwrap_or("unknown"))
                        .unwrap_or("unknown");
                    tracing::info_span!(
                        "http_request",
                        method = %request.method(),
                        uri = %request.uri(),
                        request_id = %request_id,
                    )
                })
                .on_request(|request: &axum::http::Request<_>, _span: &tracing::Span| {
                    tracing::info!("started {} {}", request.method(), request.uri());
                })
                .on_response(
                    |response: &axum::http::Response<_>,
                     latency: std::time::Duration,
                     _span: &tracing::Span| {
                        tracing::info!(
                            status = %response.status(),
                            latency_ms = ?latency.as_millis(),
                            "finished"
                        );
                    },
                ),
        )
        .layer(SetRequestIdLayer::x_request_id(GenerateRequestId))
}

/// Run the HTTP server on an already-bound listener.
///
/// `main` binds the listener itself so a busy port fails at startup with a
/// readable error, not inside a task; the bound listener is handed in here.
/// The gateway runs until the returned future is dropped (task shutdown).
pub async fn serve(listener: tokio::net::TcpListener, gateway: Gateway) -> std::io::Result<()> {
    let app = create_router(gateway);
    axum::serve(listener, app)
        .await
        .map_err(|e| std::io::Error::other(format!("{e}")))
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

/// POST /messages — authenticate, validate the body, queue it for delivery.
///
/// The `AuthedClient` argument (M4b) authenticates the caller first: any
/// failure — missing/malformed header, unknown key, disabled client —
/// rejects with the single `401 unauthorized` carrying the request id,
/// so the body is never even read. A good key reaches the body stage:
/// `ApiJson` (413/400 → standard envelope), then `RawMessage::validate`
/// collecting *every* problem. Success returns 202 Accepted.
///
/// `_client` is not used by this route yet: M5 consumes it for the
/// channel allowlist and the `messages:send` scope check.
async fn messages_handler(
    AuthedClient(_client): AuthedClient,
    Extension(request_id): Extension<RequestId>,
    ApiJson(raw): ApiJson<RawMessage>,
) -> Result<StatusCode, ApiError> {
    // `validate` collects every problem; the M3e converter maps them to a
    // 400. Attach the request id so the 400 body matches the x-request-id
    // header — every error body carries the id (§7.3).
    let _outgoing = raw.validate().map_err(|ve| {
        let id = request_id.header_value().to_str().unwrap_or("unknown");
        ApiError::from(ve).with_request_id(id)
    })?;
    // TODO(M3g): enqueue `_outgoing` on the outbox and await the ack.
    Ok(StatusCode::ACCEPTED)
}

/// Unknown routes return the standard error shape with the request ID
/// (M3 "done when": "an unknown route returns the standard error shape
/// with a request_id").
///
/// `SetRequestIdLayer` guarantees the `RequestId` extension is present.
async fn not_found_handler(Extension(request_id): Extension<RequestId>) -> ApiError {
    let id = request_id.header_value().to_str().ok();
    let err = ApiError::unknown_route("no such route");
    match id {
        Some(id) => err.with_request_id(id),
        None => err,
    }
}
