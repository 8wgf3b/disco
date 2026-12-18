use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Unknown command: {0}")]
    UnknownCommand(String),
    #[error("Discord error: {0}")]
    Discord(#[source] Box<dyn std::error::Error + Send + Sync>),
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

    // Registration errors (startup only)
    #[error("Duplicate action name: {0}")]
    DuplicateAction(String),
    #[error("Duplicate command alias: {0}")]
    DuplicateCommand(String),

    // Validation errors (from edge validation)
    #[error("Validation failed: {0}")]
    Validation(String),
}

impl From<serenity::Error> for AppError {
    fn from(e: serenity::Error) -> Self {
        Self::Discord(Box::new(e))
    }
}
