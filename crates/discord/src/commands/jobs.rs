use crate::commands::{AppError, Command};
use serenity::all::{
    self, CommandData, CreateCommand, CreateCommandOption, CreateInteractionResponse,
    CreateInteractionResponseMessage,
};

pub struct Jobs {
    subcommand: JobsSubcommand,
}

#[derive(Debug)]
enum JobsSubcommand {
    Create,
    List,
    Delete,
}

impl Command for Jobs {
    const NAME: &'static str = "jobs";
    const DESCRIPTION: &'static str = "Manage scheduled jobs";

    async fn execute(&self) -> Result<all::CreateInteractionResponse, AppError> {
        let msg = match &self.subcommand {
            JobsSubcommand::Create => "🔨 `/jobs create` - creates a new job (not wired yet)",
            JobsSubcommand::List => "📋 `/jobs list` - lists jobs in this channel (not wired yet)",
            JobsSubcommand::Delete => "🗑️ `/jobs delete` - deletes a job by ID (not wired yet)",
        };
        Ok(CreateInteractionResponse::Message(
            CreateInteractionResponseMessage::new()
                .content(msg)
                .ephemeral(true),
        ))
    }

    fn register() -> CreateCommand {
        CreateCommand::new(Self::NAME)
            .description(Self::DESCRIPTION)
            .add_option(
                CreateCommandOption::new(
                    all::CommandOptionType::SubCommand,
                    "create",
                    "Create a new job",
                )
                .add_sub_option(
                    CreateCommandOption::new(
                        all::CommandOptionType::String,
                        "action",
                        "Action to perform",
                    )
                    .required(true),
                )
                .add_sub_option(
                    CreateCommandOption::new(
                        all::CommandOptionType::String,
                        "args",
                        "Arguments for the action",
                    )
                    .required(true),
                )
                .add_sub_option(
                    CreateCommandOption::new(
                        all::CommandOptionType::String,
                        "schedule",
                        "Cron schedule expression",
                    )
                    .required(true),
                ),
            )
            .add_option(CreateCommandOption::new(
                all::CommandOptionType::SubCommand,
                "list",
                "List jobs in this channel",
            ))
            .add_option(
                CreateCommandOption::new(
                    all::CommandOptionType::SubCommand,
                    "delete",
                    "Delete a job by ID",
                )
                .add_sub_option(
                    CreateCommandOption::new(
                        all::CommandOptionType::Integer,
                        "job_id",
                        "ID of the job to delete",
                    )
                    .required(true),
                ),
            )
    }
}

impl TryFrom<&CommandData> for Jobs {
    type Error = AppError;

    fn try_from(data: &CommandData) -> Result<Self, Self::Error> {
        let subcommand = data
            .options
            .first()
            .ok_or_else(|| AppError::UnknownCommand("jobs subcommand required".to_string()))?;

        let sub = match subcommand.name.as_str() {
            "create" => JobsSubcommand::Create,
            "list" => JobsSubcommand::List,
            "delete" => JobsSubcommand::Delete,
            x => {
                return Err(AppError::UnknownCommand(format!(
                    "unknown jobs subcommand: {x}"
                )));
            }
        };

        Ok(Jobs { subcommand: sub })
    }
}
