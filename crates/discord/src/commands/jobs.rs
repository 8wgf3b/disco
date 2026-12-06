use crate::{
    commands::{AppError, Command},
    ctx::CommandCtx,
};
use serenity::all::{
    self, CommandData, CreateCommand, CreateCommandOption, CreateInteractionResponse,
    CreateInteractionResponseMessage,
};

pub struct Jobs {
    subcommand: JobsSubcommand,
}

#[derive(Debug)]
enum JobsSubcommand {
    Create {
        action: String,
        args: String,
        schedule: String,
    },
    List,
    Delete {
        job_id: i64,
    },
}

impl Command for Jobs {
    const NAME: &'static str = "jobs";
    const DESCRIPTION: &'static str = "Manage scheduled jobs";

    async fn execute(&self, _c: &CommandCtx) -> Result<all::CreateInteractionResponse, AppError> {
        let msg = match &self.subcommand {
            JobsSubcommand::Create {
                action,
                args,
                schedule,
            } => format!(
                "🔨 create: action={} args={} schedule={}",
                action, args, schedule
            ),
            JobsSubcommand::List => "📋 list".to_string(),
            JobsSubcommand::Delete { job_id } => format!("🗑️ delete job_id={}", job_id),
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
            "create" => {
                let mut action = String::new();
                let mut args = String::new();
                let mut schedule = String::new();
                if let serenity::all::CommandDataOptionValue::SubCommand(opts) = &subcommand.value {
                    for opt in opts {
                        match opt.name.as_str() {
                            "action" => action = opt.value.as_str().unwrap_or("").to_string(),
                            "args" => args = opt.value.as_str().unwrap_or("").to_string(),
                            "schedule" => schedule = opt.value.as_str().unwrap_or("").to_string(),
                            _ => {}
                        }
                    }
                }
                JobsSubcommand::Create {
                    action,
                    args,
                    schedule,
                }
            }
            "list" => JobsSubcommand::List,
            "delete" => {
                let mut job_id = 0i64;
                if let serenity::all::CommandDataOptionValue::SubCommand(opts) = &subcommand.value {
                    for opt in opts {
                        if opt.name == "job_id" {
                            job_id = opt.value.as_i64().unwrap_or(0);
                        }
                    }
                }
                JobsSubcommand::Delete { job_id }
            }
            x => {
                return Err(AppError::UnknownCommand(format!(
                    "unknown jobs subcommand: {x}"
                )));
            }
        };

        Ok(Jobs { subcommand: sub })
    }
}
