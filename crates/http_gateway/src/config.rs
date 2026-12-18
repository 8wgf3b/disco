use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    pub name: String,
    pub keys_sha256: Vec<String>,
    pub scopes: Vec<String>,
    pub channels: Vec<String>,
    pub rate_limit_per_min: u32,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    pub bind: String,
    pub wait_timeout_secs: u64,
    pub body_limit_bytes: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GatewayConfig {
    pub server: ServerConfig,
    /// alias -> Discord channel id (strings, like the wire format)
    pub channels: BTreeMap<String, String>,
    /// Each `[[clients]]` table in the file. List-shaped here; the name ->
    /// client registry is built (and duplicate names caught) in Gateway::new.
    pub clients: Vec<ClientConfig>,
}
