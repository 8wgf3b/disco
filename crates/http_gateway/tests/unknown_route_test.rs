//! M3 "done when": an unknown route returns the standard error shape with a
//! `request_id`.

use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use disco_core::outbox::OutboxHandle;
use disco_http::{Gateway, GatewayConfig, create_router};
use tower::util::ServiceExt;

/// Minimal valid config (mirrors `config_test.rs`'s shape).
fn test_config() -> GatewayConfig {
    toml::from_str(
        r#"
[server]
bind = "127.0.0.1:8080"
wait_timeout_secs = 10
body_limit_bytes = 65536

[channels]
gossip = "111111111111111111"

[[clients]]
name = "test"
keys_sha256 = ["a1b2c3d4e5f678901234567890abcdef1234567890abcdef1234567890abcdef"]
scopes = ["messages:send"]
channels = ["gossip"]
rate_limit_per_min = 30
enabled = true
"#,
    )
    .expect("test config must parse")
}

#[tokio::test]
async fn unknown_route_returns_error_shape_with_request_id() {
    let cfg = test_config();
    let outbox = OutboxHandle::new(32).0;
    let gateway = Gateway::new(cfg, outbox).expect("valid config builds a Gateway");
    let router = create_router(gateway);

    let request = Request::builder()
        .uri("/v1/does-not-exist")
        .body(axum::body::Body::empty())
        .unwrap();

    let response = router.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers().get("content-type").unwrap(),
        "application/json"
    );

    // Capture the header as an owned string before `into_body` consumes the
    // response (`to_str` borrows the HeaderValue).
    let header_id = response
        .headers()
        .get("x-request-id")
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["error"]["code"], "unknown_route");
    assert!(json["error"]["message"].is_string());

    // request_id must be present, and match the echoed response header
    let body_id = json["request_id"].as_str().expect("request_id in body");
    let header_id = header_id.expect("x-request-id header present");
    assert_eq!(
        header_id.as_str(),
        body_id,
        "header and body request_id must match"
    );
}
