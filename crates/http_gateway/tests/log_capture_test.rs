//! M4c: prove Bearer key material never lands in the gateway's log output.
//!
//! "Done when" from PHASE8A-HTTP.md §15: "the key never appears in logs" —
//! proven here the same way it would be checked on a real log file: capture
//! everything the server logs while the full auth path is exercised, then
//! assert the plaintext key is not in the captured text.

use axum::http::{Request, StatusCode};
use axum::response::Response;
use disco_core::outbox::OutboxHandle;
use disco_http::auth::hash_key;
use disco_http::{Gateway, GatewayConfig, create_router};
use std::sync::Mutex;
use tokio::sync::mpsc;
use tower::util::ServiceExt;
use tracing_test::traced_test;

thread_local! {
    static OUTBOX_RECEIVER: Mutex<Option<mpsc::Receiver<disco_core::Outbound>>> = const { Mutex::new(None) };
}

/// The plaintext Bearer key this fixture registers. Only its SHA-256
/// digest goes into the config — mirroring production, where operators
/// paste the digest, never the key.
const GOOD_KEY: &str = "svc-a-secret-key";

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
"#,
        good = hash_key(GOOD_KEY),
    );
    let cfg: GatewayConfig = toml::from_str(&toml).expect("test config must parse");
    let outbox = OutboxHandle::new(1000);
    OUTBOX_RECEIVER.with(|r| *r.lock().unwrap() = Some(outbox.1));
    create_router(Gateway::new(cfg, outbox.0).expect("config must build a Gateway"))
}

async fn post_messages(router: &axum::Router, authorization: Option<&str>) -> Response {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/v1/channels/gossip/messages")
        .header("content-type", "application/json");
    if let Some(auth) = authorization {
        builder = builder.header("authorization", auth);
    }
    let request = builder
        .body(axum::body::Body::from(r#"{ "content": "hi" }"#))
        .unwrap();
    router.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
#[traced_test]
async fn plaintext_key_never_appears_in_server_logs() {
    let router = router();

    // Drive both auth outcomes through the full router. TraceLayer logs
    // "started"/"finished" for each, including the 401.
    assert_eq!(
        post_messages(&router, Some(&format!("Bearer {GOOD_KEY}")))
            .await
            .status(),
        StatusCode::ACCEPTED,
        "a valid key + valid body reaches the handler"
    );
    assert_eq!(
        post_messages(&router, None).await.status(),
        StatusCode::UNAUTHORIZED,
        "a missing header must 401"
    );

    // Grep the captured log output — the in-test stand-in for the log
    // file. (The macro's `logs_contain`/`logs_assert` only see lines
    // under the *test's* own span; TraceLayer's lines belong to
    // disco-http's `http_request` span, so we read the whole buffer.)
    let logs =
        String::from_utf8(tracing_test::internal::global_buf().lock().unwrap().clone()).unwrap();

    // Positive control: the capture actually recorded the router's trace
    // lines — without this, the negative assertion below would pass
    // vacuously (an empty capture never "contains" the key).
    assert!(
        logs.contains("started POST /v1/channels/gossip/messages"),
        "TraceLayer lines missing from the capture, so the key-grep would be vacuous.\nCaptured:\n{logs}"
    );

    // The "done when": the plaintext key is nowhere in the log output.
    assert!(
        !logs.contains(GOOD_KEY),
        "a plaintext Bearer key leaked into the server logs:\n{logs}"
    );
}
