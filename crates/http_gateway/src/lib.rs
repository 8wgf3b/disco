//! HTTP send gateway: lets outside services post to Discord through the bot.
//!
//! See PHASE8A-HTTP.md. Depends on `disco-core` only; never imports
//! `disco-discord`. It is just another producer on the outbox.

pub mod error;
pub use error::{ApiError, ErrorDetail};

pub mod config;
pub use config::GatewayConfig;

pub mod state;
pub use state::{ClientIdentity, ConfigError, Gateway};

pub mod auth;
pub use auth::{AuthedClient, hash_key, parse_bearer};

pub mod routes;
pub use routes::{create_router, serve};

pub mod extract;
pub use extract::ApiJson;
