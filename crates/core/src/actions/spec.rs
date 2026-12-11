use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serenity::all::{CreateMessage, UserId};

/// Who triggered the invocation. More variants (Schedule, Http, Agent) will be added in later phases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Command { user: UserId },
}

impl Origin {
    /// Returns a string identifier for the surface this origin came from.
    /// Used for logging and future permission checks.
    pub fn surface(&self) -> &'static str {
        match self {
            Origin::Command { .. } => "command",
        }
    }
}

/// Permission level required to invoke an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Anyone,
    Admin,
}

/// Trait implemented by feature output types to define how they render as a Discord message.
/// `CreateMessage` works for both slash command edits (content + embeds) and Outbox sends (scheduled jobs).
pub trait DiscordPresentation {
    fn to_discord(self) -> CreateMessage;
}

/// Blanket implementation for simple text responses.
impl DiscordPresentation for String {
    fn to_discord(self) -> CreateMessage {
        CreateMessage::new().content(self)
    }
}

/// Compile-time description of a single action.
/// A marker type implements this trait, e.g. `struct Top; impl Action for Top { ... }`
pub trait Action: 'static {
    /// Unique action identifier, e.g. "reddit.top"
    const NAME: &'static str;

    /// Slash command name, e.g. "top"
    const COMMAND: &'static str;

    /// Help text shown in /help
    const HELP: &'static str;

    /// Minimum permission required to invoke this action
    const PERMISSION: Permission = Permission::Anyone;

    /// Input argument type. Must be deserializable from JSON, have a JSON Schema,
    /// and be Send + 'static for crossing the async boundary.
    type Args: DeserializeOwned + JsonSchema + Send + 'static;

    /// Output type returned by the feature. Must implement DiscordPresentation
    /// so it can be rendered as a Discord message.
    type Output: DiscordPresentation + Send + 'static;
}

/// Runtime data about an action, built from an `Action` impl.
#[derive(Debug)]
pub struct ActionSpec {
    pub name: &'static str,
    pub command: &'static str,
    pub help: &'static str,
    pub permission: Permission,
    /// JSON Schema of `A::Args`, derived via `schemars`
    pub input: serde_json::Value,
    /// Validation function built from `A::Args` (deserialize, discard, map error)
    pub validate: fn(&serde_json::Value) -> Result<(), crate::AppError>,
}

impl ActionSpec {
    /// Build an `ActionSpec` from an `Action` implementation.
    /// The schema and validate function are both derived from `A::Args`.
    pub fn of<A: Action>() -> Self {
        let schema = schemars::schema_for!(A::Args);
        let input = serde_json::to_value(schema).expect("Action args schema must serialize");

        // The validate function deserializes into A::Args and discards the result,
        // returning any deserialization error as InvalidArgs.
        let validate = |value: &serde_json::Value| -> Result<(), crate::AppError> {
            serde_json::from_value::<A::Args>(value.clone())
                .map(|_| ())
                .map_err(|e| crate::AppError::InvalidArgs(e.to_string()))
        };

        Self {
            name: A::NAME,
            command: A::COMMAND,
            help: A::HELP,
            permission: A::PERMISSION,
            input,
            validate,
        }
    }
}
