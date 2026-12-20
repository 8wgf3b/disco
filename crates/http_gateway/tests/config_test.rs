//! Integration test: the example config file must parse cleanly into our
//! raw config structs. This is the first proof that the TOML shape in
//! PHASE8A section 8 matches `GatewayConfig`.

use disco_core::outbox::OutboxHandle;
use disco_http::ConfigError;
use disco_http::Gateway;
use disco_http::GatewayConfig;
use std::fs;
use std::path::Path;

fn parse_example_config() -> GatewayConfig {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
    let config_path = workspace_root.join("config/gateway.example.toml");

    let contents = fs::read_to_string(&config_path)
        .unwrap_or_else(|_| panic!("could not read {}", config_path.display()));

    // Replace placeholder with a valid 64-char hex string for testing
    let contents = contents.replace(
        "<hex digest>",
        "a1b2c3d4e5f678901234567890abcdef1234567890abcdef1234567890abcdef",
    );

    toml::from_str(&contents)
        .unwrap_or_else(|e| panic!("failed to parse {}: {}", config_path.display(), e))
}

fn make_outbox() -> OutboxHandle {
    OutboxHandle::new(32).0
}

#[test]
fn gateway_new_accepts_valid_config() {
    let cfg = parse_example_config();

    // --- basic shape assertions ---
    assert!(
        cfg.channels.contains_key("gossip"),
        "expected 'gossip' in channels map"
    );
    assert_eq!(cfg.channels.get("gossip").unwrap(), "111111111111111111");

    assert_eq!(cfg.clients.len(), 1);
    let client = &cfg.clients[0];
    assert_eq!(client.name, "example-service");
    assert_eq!(client.scopes, vec!["messages:send"]);
    assert_eq!(client.channels, vec!["gossip"]);
    assert_eq!(client.rate_limit_per_min, 30);
    assert!(client.enabled);
    assert_eq!(client.keys_sha256.len(), 1);
    // The placeholder is replaced with a valid hash for validation to pass
    assert_eq!(
        client.keys_sha256[0],
        "a1b2c3d4e5f678901234567890abcdef1234567890abcdef1234567890abcdef"
    );

    assert_eq!(cfg.server.bind, "127.0.0.1:8080");
    assert_eq!(cfg.server.wait_timeout_secs, 10);
    assert_eq!(cfg.server.body_limit_bytes, 65536);

    assert!(Gateway::new(cfg, make_outbox()).is_ok());
}

#[test]
fn gateway_new_rejects_duplicate_channel_alias() {
    // The toml crate itself rejects duplicate keys in tables at parse time.
    let bad_toml = r#"
        [server]
        bind = "127.0.0.1:8080"
        wait_timeout_secs = 10
        body_limit_bytes = 65536

        [channels]
        gossip = "111111111111111111"
        gossip = "222222222222222222"  # duplicate!

        [[clients]]
        name = "test"
        keys_sha256 = ["abc"]
        scopes = ["messages:send"]
        channels = ["gossip"]
        rate_limit_per_min = 30
        enabled = true
    "#;

    let result = toml::from_str::<GatewayConfig>(bad_toml);
    assert!(
        result.is_err(),
        "expected parse error for duplicate channel alias"
    );
    let msg = result.unwrap_err().to_string();
    assert!(
        msg.contains("duplicate key"),
        "expected 'duplicate key' error, got: {}",
        msg
    );
}

#[test]
fn gateway_new_rejects_duplicate_client_name() {
    let mut cfg = parse_example_config();
    // Add a second client with the same name
    cfg.clients.push(cfg.clients[0].clone());

    let err = Gateway::new(cfg, make_outbox()).unwrap_err();
    assert!(matches!(err, ConfigError::DuplicateClientName(name) if name == "example-service"));
}

#[test]
fn gateway_new_rejects_unknown_channel_alias() {
    let mut cfg = parse_example_config();
    cfg.clients[0].channels.push("nonexistent".to_string());

    let err = Gateway::new(cfg, make_outbox()).unwrap_err();
    assert!(
        matches!(err, ConfigError::UnknownChannelAlias { client, alias } if client == "example-service" && alias == "nonexistent")
    );
}

#[test]
fn gateway_new_rejects_invalid_key_hash() {
    let mut cfg = parse_example_config();
    cfg.clients[0].keys_sha256[0] = "not-a-valid-hash".to_string();

    let err = Gateway::new(cfg, make_outbox()).unwrap_err();
    assert!(
        matches!(err, ConfigError::InvalidKeyHash { client, hash } if client == "example-service" && hash == "not-a-valid-hash")
    );
}

#[test]
fn gateway_new_rejects_empty_scopes() {
    let mut cfg = parse_example_config();
    cfg.clients[0].scopes.clear();

    let err = Gateway::new(cfg, make_outbox()).unwrap_err();
    assert!(matches!(err, ConfigError::EmptyScopes(name) if name == "example-service"));
}

#[test]
fn gateway_new_rejects_zero_body_limit() {
    let mut cfg = parse_example_config();
    cfg.server.body_limit_bytes = 0;

    let err = Gateway::new(cfg, make_outbox()).unwrap_err();
    assert!(matches!(err, ConfigError::InvalidBodyLimit(0)));
}

#[test]
fn gateway_new_rejects_short_key_hash() {
    let mut cfg = parse_example_config();
    cfg.clients[0].keys_sha256[0] = "abc".to_string(); // too short

    let err = Gateway::new(cfg, make_outbox()).unwrap_err();
    assert!(matches!(err, ConfigError::InvalidKeyHash { .. }));
}

#[test]
fn gateway_new_rejects_non_hex_key_hash() {
    let mut cfg = parse_example_config();
    cfg.clients[0].keys_sha256[0] =
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz".to_string(); // 64 chars but not hex

    let err = Gateway::new(cfg, make_outbox()).unwrap_err();
    assert!(matches!(err, ConfigError::InvalidKeyHash { .. }));
}
