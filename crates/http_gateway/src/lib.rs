//! HTTP send gateway: lets outside services post to Discord through the bot.
//!
//! See PHASE8A-HTTP.md. Depends on `disco-core` only; never imports
//! `disco-discord`. It is just another producer on the outbox.

/// Placeholder so the empty crate compiles. Removed in M1 when the real
/// config types land.
pub mod config;
pub use config::GatewayConfig;

pub mod state;
pub use state::{ConfigError, Gateway};
