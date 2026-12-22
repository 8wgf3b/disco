//! M4b router tests: one *indistinguishable* 401 for every auth failure
//! (missing header, wrong scheme, empty token, unknown key, disabled
//! client); a good key reaches the handler; and `/v1/health` stays open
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
use tower::util::ServiceExt;

/// Registered, enabled client — the only key that authenticates here.
const GOOD_KEY: &str = "svc-a-key";
/// Registered but `enabled = false` — its key must 401 like an unknown one.
const DEAD_KEY: &str = "svc-off-key";

fn router() -> axum::Router {
    let toml = format!(
        r#"
[server]
bind = "127.0.0.1:8080"
wait_timeout_secs = 10
body_limit_bytes = 65536

[channels]
gossip = "111111111111111111"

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
"#,
        good = hash_key(GOOD_KEY),
        dead = hash_key(DEAD_KEY),
    );
    let cfg: GatewayConfig = toml::from_str(&toml).expect("test config must parse");
    let outbox = OutboxHandle::new(8).0;
    create_router(Gateway::new(cfg, outbox).expect("config must build a Gateway"))
}

async fn post_messages(router: &axum::Router, authorization: Option<&str>) -> Response {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/messages")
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
