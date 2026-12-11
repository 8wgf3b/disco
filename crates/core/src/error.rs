use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Unknown command: {0}")]
    UnknownCommand(String),
    #[error("Discord error: {0}")]
    Discord(#[from] serenity::Error),
    #[error("Outbox Closed")]
    OutboxClosed,
    #[error("Storage error: {0}")]
    Storage(#[source] Box<dyn std::error::Error + Send + Sync>),

    // Action-related errors
    #[error("Action not found: {0}")]
    ActionNotFound(String),
    #[error("Invalid arguments: {0}")]
    InvalidArgs(String),
    #[error("Action invocation dropped (actor died)")]
    ActionDropped,
    #[error("Action inbox closed")]
    ActionInboxClosed,
    #[error("Action error: {0}")]
    Action(#[source] Box<dyn std::error::Error + Send + Sync>),
}
