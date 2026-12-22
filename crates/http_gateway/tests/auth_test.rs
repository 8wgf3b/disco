//! M4 unit tests: fingerprint lookup on `Gateway`, the `enabled` filter,
//! and the lowercase-canonical hash rule.
//!
//! `parse_bearer` / `hash_key` unit tests live next to their code in
//! `src/auth.rs`.

use disco_core::outbox::OutboxHandle;
use disco_http::config::{ClientConfig, GatewayConfig, ServerConfig};
use disco_http::{ConfigError, Gateway};
use std::collections::BTreeMap;

// 64-char lowercase digests. KEY_A/KEY_B contain letters so the
// uppercase-rejection test is meaningful (digit-only keys are invariant
// under to_uppercase).
const KEY_A: &str = "a1b2c3d4a1b2c3d4a1b2c3d4a1b2c3d4a1b2c3d4a1b2c3d4a1b2c3d4a1b2c3d4";
const KEY_B: &str = "b2c3d4e5b2c3d4e5b2c3d4e5b2c3d4e5b2c3d4e5b2c3d4e5b2c3d4e5b2c3d4e5";
const KEY_DISABLED: &str = "c3d4e5f6c3d4e5f6c3d4e5f6c3d4e5f6c3d4e5f6c3d4e5f6c3d4e5f6c3d4e5f6";

fn fixture_config() -> GatewayConfig {
    let mut channels = BTreeMap::new();
    channels.insert("gossip".to_string(), "111111111111111111".to_string());
    GatewayConfig {
        server: ServerConfig {
            bind: "127.0.0.1:0".to_string(),
            wait_timeout_secs: 10,
            body_limit_bytes: 4096,
        },
        channels,
        clients: vec![
            ClientConfig {
                name: "svc-a".to_string(),
                keys_sha256: vec![KEY_A.to_string(), KEY_B.to_string()],
                scopes: vec!["messages:send".to_string()],
                channels: vec!["gossip".to_string()],
                rate_limit_per_min: 30,
                enabled: true,
            },
            ClientConfig {
                name: "svc-off".to_string(),
                keys_sha256: vec![KEY_DISABLED.to_string()],
                scopes: vec!["messages:send".to_string()],
                channels: vec!["gossip".to_string()],
                rate_limit_per_min: 10,
                enabled: false,
            },
        ],
    }
}

fn fixture_gateway() -> Gateway {
    let outbox = OutboxHandle::new(4).0;
    Gateway::new(fixture_config(), outbox).expect("fixture config must be valid")
}

#[test]
fn lookup_finds_registered_keys() {
    let gateway = fixture_gateway();
    let svc_a = gateway
        .lookup_client(KEY_A)
        .expect("KEY_A must be registered");
    assert_eq!(svc_a.name, "svc-a");
    assert!(gateway.lookup_client(KEY_B).is_some());
}

#[test]
fn lookup_misses_unknown_keys() {
    let gateway = fixture_gateway();
    assert!(gateway.lookup_client(&"e".repeat(64)).is_none());
    // Not a 64-char digest at all (only reachable from internal callers).
    assert!(gateway.lookup_client("abc").is_none());
}

#[test]
fn disabled_client_keys_are_not_registered() {
    let gateway = fixture_gateway();
    assert!(
        gateway.lookup_client(KEY_DISABLED).is_none(),
        "a disabled client's key must 401 like an unknown key"
    );
}

#[test]
fn client_identity_policy_helpers() {
    let gateway = fixture_gateway();
    let svc_a = gateway.lookup_client(KEY_A).expect("svc-a registered");
    // Fixture: scopes = ["messages:send"], channels = ["gossip"].
    assert!(svc_a.has_scope("messages:send"));
    assert!(!svc_a.has_scope("actions:invoke"));
    assert!(svc_a.allows_channel("gossip"));
    assert!(!svc_a.allows_channel("news"));
}

#[test]
fn uppercase_key_hashes_are_rejected_at_load() {
    // `hash_key` only ever emits lowercase, so an uppercase config entry
    // could never authenticate — fail loud at startup instead.
    let mut cfg = fixture_config();
    cfg.clients[0].keys_sha256[0] = KEY_A.to_uppercase();
    let outbox = OutboxHandle::new(4).0;
    assert!(matches!(
        Gateway::new(cfg, outbox),
        Err(ConfigError::InvalidKeyHash { .. })
    ));
}
