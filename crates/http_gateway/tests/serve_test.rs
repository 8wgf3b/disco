//! M3g: `serve` actually runs over the wire.
//!
//! Binds a real (ephemeral) loopback listener, spawns `disco_http::serve`,
//! and issues plain HTTP/1.1 requests over a raw TCP socket — no Discord,
//! no fixed port. This is the "curl health returns ok" criterion, minus a
//! live Discord bot.

use disco_core::outbox::OutboxHandle;
use disco_http::{Gateway, GatewayConfig, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Minimal valid config; `server.bind` is unused here because we hand `serve`
/// our own ephemeral listener (mirrors `unknown_route_test`'s config shape).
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

/// Issue a plain `GET {path}` over a fresh TCP connection and read the whole
/// response (server is asked to close the connection).
async fn raw_get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf).into_owned()
}

#[tokio::test]
async fn serve_health_and_unknown_route_over_the_wire() {
    let gateway = Gateway::new(test_config(), OutboxHandle::new(32).0).expect("valid config");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = tokio::spawn(async move {
        // `serve` runs until the task is aborted at the end of the test.
        serve(listener, gateway).await
    });

    // Health: the M3 "done when" curl check.
    let health = raw_get(port, "/v1/health").await;
    assert!(
        health.starts_with("HTTP/1.1 200"),
        "expected 200, got: {health}"
    );
    assert!(health.contains("ok"), "expected 'ok' body, got: {health}");

    // Unknown route returns the standard envelope, not axum's default text.
    let not_found = raw_get(port, "/does-not-exist").await;
    assert!(
        not_found.starts_with("HTTP/1.1 404"),
        "expected 404, got: {not_found}"
    );
    assert!(
        not_found.contains("\"unknown_route\""),
        "404 body must carry our code, got: {not_found}"
    );
    assert!(
        not_found.contains("\"request_id\""),
        "404 body must carry a request_id, got: {not_found}"
    );

    server.abort();
}
