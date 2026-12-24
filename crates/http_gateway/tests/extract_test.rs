//! M3f: `ApiJson` extractor behaviour (PHASE8A-HTTP.md §6, §7.3).
//!
//! Each test drives a real request through the full router (request-id,
//! trace, body-limit layers included) via tower `oneshot`, so the
//! assertions cover the envelope a caller actually sees.

use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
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

/// A known plaintext key the test config registers. `make_router_with_limit`
/// hashes it into `keys_sha256`, and every request authenticates as
/// `Bearer test-key` (M4b).
const TEST_KEY: &str = "test-key";

/// Build a router whose `server.body_limit_bytes` is `body_limit`, with a
/// single client registered under [`TEST_KEY`].
fn make_router_with_limit(body_limit: usize) -> axum::Router {
    let key_hash = hash_key(TEST_KEY);
    let toml = format!(
        r#"
[server]
bind = "127.0.0.1:8080"
wait_timeout_secs = 10
body_limit_bytes = {body_limit}

[channels]
gossip = "111111111111111111"

[[clients]]
name = "test"
keys_sha256 = ["{key_hash}"]
scopes = ["messages:send"]
channels = ["gossip"]
rate_limit_per_min = 30
enabled = true
"#
    );
    let cfg: GatewayConfig = toml::from_str(&toml).expect("test config must parse");
    let outbox = OutboxHandle::new(1000);
    OUTBOX_RECEIVER.with(|r| *r.lock().unwrap() = Some(outbox.1));
    let gateway = Gateway::new(cfg, outbox.0).expect("valid config builds a Gateway");
    create_router(gateway)
}

/// A valid `Authorization` header authenticating as the registered test client.
fn auth_header() -> String {
    format!("Bearer {TEST_KEY}")
}

#[tokio::test]
async fn valid_message_returns_202() {
    let router = make_router_with_limit(65536);

    let request = Request::builder()
        .method("POST")
        .uri("/v1/channels/gossip/messages")
        .header("content-type", "application/json")
        .header("authorization", auth_header())
        .body(axum::body::Body::from(r#"{ "content": "hello" }"#))
        .unwrap();

    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn malformed_json_returns_400_with_request_id() {
    let router = make_router_with_limit(65536);

    let request = Request::builder()
        .method("POST")
        .uri("/v1/channels/gossip/messages")
        .header("content-type", "application/json")
        .header("authorization", auth_header())
        .body(axum::body::Body::from("{ oops, not json"))
        .unwrap();

    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["error"]["code"], "invalid_request");
    assert!(json["error"]["message"].is_string());
    assert!(json["request_id"].is_string(), "400 must carry request_id");
}

#[tokio::test]
async fn wrong_shape_returns_400_with_request_id() {
    let router = make_router_with_limit(65536);

    // `content` must be a string; a number is a type mismatch serde reports.
    let request = Request::builder()
        .method("POST")
        .uri("/v1/channels/gossip/messages")
        .header("content-type", "application/json")
        .header("authorization", auth_header())
        .body(axum::body::Body::from(r#"{ "content": 123 }"#))
        .unwrap();

    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["error"]["code"], "invalid_request");
    let message = json["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("123"),
        "message should reference the offending value, was: {message}"
    );
    assert!(json["request_id"].is_string());
}

#[tokio::test]
async fn oversized_body_returns_413_with_request_id() {
    // Small limit so a modest body already exceeds it.
    let router = make_router_with_limit(128);

    let body = serde_json::json!({ "content": "a".repeat(300) }).to_string();
    assert!(body.len() > 128, "test body must exceed the 128-byte limit");

    let request = Request::builder()
        .method("POST")
        .uri("/v1/channels/gossip/messages")
        .header("content-type", "application/json")
        .header("authorization", auth_header())
        .body(axum::body::Body::from(body))
        .unwrap();

    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["error"]["code"], "payload_too_large");
    assert!(json["request_id"].is_string(), "413 must carry request_id");
}

#[tokio::test]
async fn validation_failure_returns_all_details() {
    let router = make_router_with_limit(65536);

    // Five distinct problems: content too long, three unsupported fields,
    // and "must have content or embeds" (the content error nulls it out).
    let body = serde_json::json!({
        "content": "a".repeat(2500),
        "components": {},
        "sticker_ids": ["123"],
        "thread": {}
    })
    .to_string();

    let request = Request::builder()
        .method("POST")
        .uri("/v1/channels/gossip/messages")
        .header("content-type", "application/json")
        .header("authorization", auth_header())
        .body(axum::body::Body::from(body))
        .unwrap();

    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["error"]["code"], "invalid_request");
    let details: Vec<Value> = json["error"]["details"].as_array().cloned().unwrap();
    let paths: Vec<&str> = details
        .iter()
        .map(|d| d["path"].as_str().unwrap())
        .collect();

    // Every problem is reported — caller can fix all in one retry.
    for expected in ["/content", "/components", "/sticker_ids", "/thread"] {
        assert!(
            paths.contains(&expected),
            "expected detail path {expected} in {paths:?}"
        );
    }
    assert!(json["request_id"].is_string());
}
