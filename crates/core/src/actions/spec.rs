use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tracing::debug;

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

        debug!(action = A::NAME, "registered action spec");

        // The validate function deserializes into A::Args by reference and discards the result,
        // returning any deserialization error as InvalidArgs without cloning the JSON tree.
        let validate = |value: &serde_json::Value| -> Result<(), crate::AppError> {
            A::Args::deserialize(value).map(|_| ()).map_err(|e| {
                debug!(action = A::NAME, error = %e, "action validation failed");
                crate::AppError::InvalidArgs(e.to_string())
            })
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Deserialize, JsonSchema)]
    #[allow(dead_code)]
    struct TestArgs {
        count: u32,
        query: String,
    }

    struct TestAction;

    impl Action for TestAction {
        const NAME: &'static str = "test.action";
        const COMMAND: &'static str = "test";
        const HELP: &'static str = "Help for test action";
        const PERMISSION: Permission = Permission::Anyone;

        type Args = TestArgs;
        type Output = String;
    }

    #[test]
    fn spec_of_builds_correct_metadata() {
        let spec = ActionSpec::of::<TestAction>();
        assert_eq!(spec.name, "test.action");
        assert_eq!(spec.command, "test");
        assert_eq!(spec.help, "Help for test action");
        assert_eq!(spec.permission, Permission::Anyone);

        // Verify JSON schema derived from TestArgs
        let properties = &spec.input["properties"];
        assert!(properties.get("count").is_some());
        assert!(properties.get("query").is_some());

        let required = spec.input["required"]
            .as_array()
            .expect("required should be an array");
        assert!(required.iter().any(|v| v == "count"));
        assert!(required.iter().any(|v| v == "query"));
    }

    #[test]
    fn spec_validate_accepts_valid_args() {
        let spec = ActionSpec::of::<TestAction>();
        let valid_json = json!({
            "count": 10,
            "query": "rust"
        });

        let result = (spec.validate)(&valid_json);
        assert!(result.is_ok());
    }

    #[test]
    fn spec_validate_rejects_missing_field() {
        let spec = ActionSpec::of::<TestAction>();
        let missing_query = json!({
            "count": 10
        });

        let err = (spec.validate)(&missing_query).unwrap_err();
        match err {
            crate::AppError::InvalidArgs(msg) => {
                assert!(
                    msg.contains("query"),
                    "Error should mention missing field: {msg}"
                );
            }
            other => panic!("Expected InvalidArgs, got: {other:?}"),
        }
    }

    #[test]
    fn spec_validate_rejects_wrong_type() {
        let spec = ActionSpec::of::<TestAction>();
        let wrong_type = json!({
            "count": "not_a_number",
            "query": "rust"
        });

        let err = (spec.validate)(&wrong_type).unwrap_err();
        match err {
            crate::AppError::InvalidArgs(msg) => {
                assert!(
                    msg.contains("count") || msg.contains("invalid type"),
                    "Error should mention type issue: {msg}"
                );
            }
            other => panic!("Expected InvalidArgs, got: {other:?}"),
        }
    }
}
