//! M4b router tests: one *indistinguishable* 401 for every auth failure
//! (missing header, wrong scheme, empty token, unknown key, disabled
//! client); a good key reaches the handler; M5.1 adds the 403 `forbidden`
//! for a client lacking `messages:send`; `/v1/health` stays open
//! for load balancers.
//!
//! Driven the same way as `extract_test.rs`: a real router through
//! tower `oneshot` — no sockets, no Discord.

use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use disco_core::outbox::OutboxHandle;
use disco_http::auth::hash_key;
use disco_http::{Gateway, GatewayConfig, create_router};
use serde_json::Value;
use std::sync::Mutex;
use tokio::sync::mpsc;
use tower::util::ServiceExt;

thread_local! {
    static OUTBOX_RECEIVER: Mutex<Option<mpsc::Receiver<disco_core::Outbound>>> = const { Mutex::new(None) };
}

/// Registered, enabled client — the only key that authenticates here.
const GOOD_KEY: &str = "svc-a-key";
/// Registered but `enabled = false` — its key must 401 like an unknown one.
const DEAD_KEY: &str = "svc-off-key";
/// Registered and enabled, but its scope list lacks `messages:send`
/// (M5: 403 `forbidden` — auth passed, policy failed).
const NO_SEND_KEY: &str = "svc-nosend-key";

fn router() -> axum::Router {
    let toml = format!(
        r#"
[server]
bind = "127.0.0.1:8080"
wait_timeout_secs = 10
body_limit_bytes = 65536

[channels]
gossip = "111111111111111111"
press = "222222222222222222"

[[clients]]
name = "svc-a"
keys_sha256 = ["{good}"]
scopes = ["messages:send"]
channels = ["gossip"]
rate_limit_per_min = 30
enabled = true

[[clients]]
name = "svc-off"
keys_sha256 = ["{dead}"]
scopes = ["messages:send"]
channels = ["gossip"]
rate_limit_per_min = 10
enabled = false

[[clients]]
name = "svc-nosend"
keys_sha256 = ["{no_send}"]
scopes = ["channels:read"]
channels = ["gossip"]
rate_limit_per_min = 10
enabled = true
"#,
        good = hash_key(GOOD_KEY),
        dead = hash_key(DEAD_KEY),
        no_send = hash_key(NO_SEND_KEY),
    );
    let cfg: GatewayConfig = toml::from_str(&toml).expect("test config must parse");
    let outbox = OutboxHandle::new(1000);
    OUTBOX_RECEIVER.with(|r| *r.lock().unwrap() = Some(outbox.1));
    create_router(Gateway::new(cfg, outbox.0).expect("config must build a Gateway"))
}

async fn post_messages(router: &axum::Router, authorization: Option<&str>) -> Response {
    post_messages_to(router, "/v1/channels/gossip/messages", authorization).await
}

/// [`post_messages`] against an arbitrary channel alias (M5.3).
async fn post_messages_to(
    router: &axum::Router,
    uri: &str,
    authorization: Option<&str>,
) -> Response {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(auth) = authorization {
        builder = builder.header("authorization", auth);
    }
    let request = builder
        .body(axum::body::Body::from(r#"{ "content": "hi" }"#))
        .unwrap();
    router.clone().oneshot(request).await.unwrap()
}

/// `(status, error code, error message, has request_id)` of an error
/// response — the shape an attacker can actually observe.
async fn error_shape(response: Response) -> (StatusCode, String, String, bool) {
    let status = response.status();
    assert!(
        (400..600).contains(&status.as_u16()),
        "expected an error response, got {status}"
    );
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    (
        status,
        json["error"]["code"].as_str().unwrap().to_string(),
        json["error"]["message"].as_str().unwrap().to_string(),
        json["request_id"].is_string(),
    )
}

#[tokio::test]
async fn every_auth_failure_is_the_same_401() {
    let router = router();
    let failures: Vec<Option<String>> = vec![
        None,                                   // no header at all
        Some("Basic abc".to_string()),          // wrong scheme
        Some("bearer abc".to_string()),         // lowercase scheme
        Some("Bearer  abc".to_string()),        // double space
        Some("Bearer ".to_string()),            // empty token
        Some("Bearer unregistered-key".into()), // unknown key
        Some(format!("Bearer {DEAD_KEY}")),     // disabled client
    ];

    let mut shapes: Vec<_> = Vec::new();
    for auth in &failures {
        shapes.push(error_shape(post_messages(&router, auth.as_deref()).await).await);
    }

    for (i, (status, ..)) in shapes.iter().enumerate() {
        assert_eq!(
            *status,
            StatusCode::UNAUTHORIZED,
            "failure #{i} must be a 401, got {status}"
        );
    }
    // Code + message identical across all seven — the only per-request
    // field is request_id. That is the M4 "indistinguishable 401s".
    for shape in shapes.iter().skip(1) {
        assert_eq!(
            (&shape.1, &shape.2),
            (&shapes[0].1, &shapes[0].2),
            "auth failures must be indistinguishable"
        );
    }
    assert_eq!(shapes[0].1, "unauthorized");
    assert_eq!(shapes[0].2, "missing or invalid credentials");
    for (_, _, _, has_id) in &shapes {
        assert!(*has_id, "401 body must carry request_id (§7.3)");
    }
}

#[tokio::test]
async fn good_key_reaches_the_handler() {
    let router = router();
    let response = post_messages(&router, Some(format!("Bearer {GOOD_KEY}").as_str())).await;
    assert_eq!(
        response.status(),
        StatusCode::ACCEPTED,
        "a valid key + valid body must reach the handler (202)"
    );
}

#[tokio::test]
async fn client_without_scope_gets_403() {
    let router = router();
    let response = post_messages(&router, Some(format!("Bearer {NO_SEND_KEY}").as_str())).await;
    let (status, code, message, has_id) = error_shape(response).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "lacking the scope must 403");
    assert_eq!(code, "forbidden");
    assert_eq!(message, "client lacks the required scope");
    assert!(has_id, "403 body must carry request_id (§7.3)");
}

/// M5.3: an alias missing from `[channels]` → 404 `unknown_channel`,
/// with the request id like every other error body (§7.3).
#[tokio::test]
async fn unknown_alias_gets_404_unknown_channel() {
    let router = router();
    let response = post_messages_to(
        &router,
        "/v1/channels/hallway/messages",
        Some(format!("Bearer {GOOD_KEY}").as_str()),
    )
    .await;
    let (status, code, _message, has_id) = error_shape(response).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "unknown alias must 404");
    assert_eq!(code, "unknown_channel");
    assert!(has_id, "404 body must carry request_id (§7.3)");
}

/// M5.3 (§10): a *known* alias the client is not allowed on must answer
/// the exact same 404 as a nonexistent one — otherwise callers could
/// probe which channels exist.
#[tokio::test]
async fn not_allowed_alias_is_indistinguishable_from_unknown() {
    let router = router();
    let auth = format!("Bearer {GOOD_KEY}");
    let unknown = error_shape(
        post_messages_to(
            &router,
            "/v1/channels/hallway/messages",
            Some(auth.as_str()),
        )
        .await,
    )
    .await;
    // `press` exists in `[channels]` but no client's allowlist names it.
    let not_allowed = error_shape(
        post_messages_to(&router, "/v1/channels/press/messages", Some(auth.as_str())).await,
    )
    .await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert_eq!(not_allowed.0, StatusCode::NOT_FOUND);
    assert_eq!(unknown.1, not_allowed.1, "same error code");
    assert_eq!(unknown.2, not_allowed.2, "same message");
    assert_eq!(unknown.3, not_allowed.3, "same request_id presence");
}

#[tokio::test]
async fn health_stays_open_without_auth() {
    let router = router();
    let request = Request::builder()
        .method("GET")
        .uri("/v1/health")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(std::str::from_utf8(&bytes).unwrap(), "ok");
}
