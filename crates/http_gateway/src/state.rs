use crate::config::GatewayConfig;
use disco_core::outbox::OutboxHandle;
use std::collections::BTreeMap;
use std::fmt;
use subtle::ConstantTimeEq;
use thiserror::Error;

#[derive(Clone)]
pub struct Gateway {
    // validated registry will go here
    client_by_key: BTreeMap<String, ClientIdentity>, // key hash -> client
    // alias -> channel id (already validated)
    channels: BTreeMap<String, String>,
    outbox: OutboxHandle,
    // operator-tunable request-body ceiling from config (M3d)
    body_limit_bytes: usize,
    // operator-tunable ceiling for outbox send timeout (M5.4, §11)
    wait_timeout_secs: u64,
}

impl fmt::Debug for Gateway {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gateway")
            .field("client_by_key", &self.client_by_key)
            .field("channels", &self.channels)
            .field("outbox", &"<OutboxHandle>")
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct ClientIdentity {
    pub name: String,
    pub scopes: Vec<String>,
    pub allowed_channels: Vec<String>,
    pub rate_limit_per_min: u32,
}

impl ClientIdentity {
    /// Does this client hold the named scope (e.g. `messages:send`)?
    ///
    /// Per-client policy check: the lists are the client's *own* config,
    /// not secrets, so a plain linear scan is correct and simple.
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }

    /// Is the channel alias on this client's allowlist?
    pub fn allows_channel(&self, alias: &str) -> bool {
        self.allowed_channels.iter().any(|a| a == alias)
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("duplicate client name: {0}")]
    DuplicateClientName(String),
    #[error("client '{client}' references unknown channel alias: {alias}")]
    UnknownChannelAlias { client: String, alias: String },
    #[error("client '{client}' has invalid key hash: {hash} (must be 64 lowercase hex chars)")]
    InvalidKeyHash { client: String, hash: String },
    #[error("client '{0}' has empty scopes")]
    EmptyScopes(String),
    #[error("server.body_limit_bytes must be > 0 (got {0})")]
    InvalidBodyLimit(usize),
}

impl Gateway {
    pub fn new(cfg: GatewayConfig, outbox: OutboxHandle) -> Result<Self, ConfigError> {
        // 1. Check duplicate client names
        let mut seen_names = std::collections::BTreeSet::new();
        for client in &cfg.clients {
            if !seen_names.insert(&client.name) {
                return Err(ConfigError::DuplicateClientName(client.name.clone()));
            }
        }

        // 2. Build set of valid channel aliases for cross-reference
        let valid_aliases: std::collections::BTreeSet<_> = cfg.channels.keys().cloned().collect();

        // 3. Validate each client
        let mut client_by_key = BTreeMap::new();
        for client in &cfg.clients {
            // 3a. Empty scopes
            if client.scopes.is_empty() {
                return Err(ConfigError::EmptyScopes(client.name.clone()));
            }

            // 3b. Unknown channel aliases in client's allowlist
            for alias in &client.channels {
                if !valid_aliases.contains(alias) {
                    return Err(ConfigError::UnknownChannelAlias {
                        client: client.name.clone(),
                        alias: alias.clone(),
                    });
                }
            }

            // 3c. Invalid key hashes (must be 64 lowercase hex chars)
            for hash in &client.keys_sha256 {
                if !is_valid_sha256_hash(hash) {
                    return Err(ConfigError::InvalidKeyHash {
                        client: client.name.clone(),
                        hash: hash.clone(),
                    });
                }
                // 3d. Disabled clients are validated but never registered:
                //     their keys 401 exactly like unknown keys (M4).
                if !client.enabled {
                    continue;
                }
                // Register each key hash -> client identity
                client_by_key.insert(
                    hash.clone(),
                    ClientIdentity {
                        name: client.name.clone(),
                        scopes: client.scopes.clone(),
                        allowed_channels: client.channels.clone(),
                        rate_limit_per_min: client.rate_limit_per_min,
                    },
                );
            }
        }

        if cfg.server.body_limit_bytes == 0 {
            // A zero body limit would reject every POST; treat as misconfig.
            return Err(ConfigError::InvalidBodyLimit(cfg.server.body_limit_bytes));
        }

        Ok(Gateway {
            client_by_key,
            channels: cfg.channels,
            outbox,
            body_limit_bytes: cfg.server.body_limit_bytes,
            wait_timeout_secs: cfg.server.wait_timeout_secs,
        })
    }

    /// Request-body ceiling (bytes) from config; applied at the HTTP boundary (M3d).
    pub fn body_limit_bytes(&self) -> usize {
        self.body_limit_bytes
    }

    /// Outbox send timeout ceiling from config; applied when enqueueing (M5.4, §11).
    pub fn wait_timeout_secs(&self) -> u64 {
        self.wait_timeout_secs
    }

    /// Resolve a channel alias to the configured Discord channel id.
    ///
    /// `None` when the alias is not in `[channels]`. Callers combine this
    /// with [`ClientIdentity::allows_channel`] and answer both failures with
    /// the same 404, keeping unknown and not-allowed indistinguishable (§10).
    pub fn resolve_channel(&self, alias: &str) -> Option<&String> {
        self.channels.get(alias)
    }

    /// Access the outbox handle for enqueueing (M5.4).
    pub fn outbox(&self) -> &OutboxHandle {
        &self.outbox
    }

    /// Constant-time lookup of a client by key fingerprint (M4).
    ///
    /// The query is compared against **every** registered fingerprint before
    /// anything is decided — no early exit — so a miss does not reveal which
    /// fingerprints are registered. `subtle::ct_eq` examines all bytes of
    /// each pair; lengths are equal here (both sides are 64-char digests),
    /// so the length check never branches in the real path.
    ///
    /// `key_hash` must be the 64-char lowercase output of
    /// [`crate::auth::hash_key`]; stored hashes are validated to the same
    /// canonical form in `new`.
    pub fn lookup_client(&self, key_hash: &str) -> Option<&ClientIdentity> {
        let mut found: Option<&ClientIdentity> = None;
        for (stored, client) in &self.client_by_key {
            // `bool::from(choice)` is the sanctioned end-of-verification
            // conversion: all comparisons above ran unconditionally.
            let matched = bool::from(stored.as_bytes().ct_eq(key_hash.as_bytes()));
            if matched {
                found = Some(client);
            }
        }
        found
    }
}

/// Check if a string is a valid canonical SHA-256 hex digest: 64
/// *lowercase* hex chars.
///
/// Canonical lowercase matters: `auth::hash_key` always emits lowercase,
/// so an uppercase config entry would never match a presented key and
/// fail silently. Rejecting it at load fails loud instead.
fn is_valid_sha256_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
