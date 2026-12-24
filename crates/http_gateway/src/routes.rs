//! HTTP routes for the Discord send gateway.
//!
//! Route handlers for POST /v1/channels/{channel}/messages and
//! GET /v1/health.

use axum::{
    Router,
    extract::{DefaultBodyLimit, Extension, Path, State},
    http::{HeaderName, StatusCode},
    routing::{get, post},
};
use disco_core::message::RawMessage;
use disco_core::{ChannelId, Outbound};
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
        .route("/v1/channels/:channel/messages", post(messages_handler))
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

/// POST /v1/channels/{channel}/messages — authenticate, validate the body,
/// queue it for delivery.
///
/// `AuthedClient` argument (M4b) authenticates the caller first: any
/// failure — missing/malformed header, unknown key, disabled client —
/// rejects with the single `401 unauthorized` carrying the request id,
/// so the body is never even read. Then M5's policy checks run:
/// `messages:send` scope (`403 forbidden`), then `ApiJson` (413/400 →
/// standard envelope), then `RawMessage::validate` collecting *every*
/// problem. Success returns 202 Accepted.
///
/// The `channel` path segment names the destination alias (M5.2); it is
/// resolved against `Gateway.channels` (M5.3) and M5.4 hands the id to
/// the outbox.
async fn messages_handler(
    AuthedClient(client): AuthedClient,
    Extension(request_id): Extension<RequestId>,
    State(gateway): State<Gateway>,
    Path(channel): Path<String>,
    ApiJson(raw): ApiJson<RawMessage>,
) -> Result<StatusCode, ApiError> {
    // Scope check before the body is validated (§6.4: 403 `forbidden`
    // when the client lacks the scope). Attach the request id so the 403
    // body matches the x-request-id header — every error body carries
    // the id (§7.3).
    if !client.has_scope("messages:send") {
        let id = request_id.header_value().to_str().unwrap_or("unknown");
        return Err(ApiError::forbidden("client lacks the required scope").with_request_id(id));
    }
    // Channel policy (§6.4/§10): the alias must exist in `[channels]`
    // AND be on this client's allowlist. Both failures answer with the
    // same 404 `unknown_channel`, so a caller cannot tell "no such
    // channel" apart from "channel you may not use".
    let channel_id = gateway
        .resolve_channel(&channel)
        .filter(|_| client.allows_channel(&channel));
    let channel_id_str = match channel_id {
        Some(id) => id.clone(),
        None => {
            let id = request_id.header_value().to_str().unwrap_or("unknown");
            return Err(ApiError::unknown_channel("unknown channel").with_request_id(id));
        }
    };
    // `validate` collects every problem; the M3e converter maps them to a
    // 400. Attach the request id so the 400 body matches the x-request-id
    // header — every error body carries the id (§7.3).
    let outgoing = raw.validate().map_err(|ve| {
        let id = request_id.header_value().to_str().unwrap_or("unknown");
        ApiError::from(ve).with_request_id(id)
    })?;
    // Enqueue on the outbox under a timeout (M5.4, §11).
    let channel_id: u64 = channel_id_str
        .parse()
        .expect("channel id validated numeric at load");
    let outbound = Outbound::Send {
        channel_id: ChannelId::new(channel_id),
        message: outgoing.to_create_message(),
    };
    let timeout = std::time::Duration::from_secs(gateway.wait_timeout_secs());
    let outbox = gateway.outbox().clone();
    tokio::time::timeout(timeout, outbox.send(outbound))
        .await
        .map_err(|_| {
            let id = request_id.header_value().to_str().unwrap_or("unknown");
            ApiError::queue_full("outbox did not accept in time").with_request_id(id)
        })?
        .map_err(|e| {
            let id = request_id.header_value().to_str().unwrap_or("unknown");
            ApiError::from(e).with_request_id(id)
        })?;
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
