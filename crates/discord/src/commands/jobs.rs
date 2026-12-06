use crate::{
    commands::{AppError, Command},
    ctx::CommandCtx,
};
use serenity::all::{
    self, CommandData, CreateCommand, CreateCommandOption, CreateEmbed, CreateInteractionResponse,
    CreateInteractionResponseMessage,
};

use disco_core::NewJob;
use tracing::{debug, info};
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

    async fn execute(&self, ctx: &CommandCtx) -> Result<all::CreateInteractionResponse, AppError> {
        let subcommand_name = match &self.subcommand {
            JobsSubcommand::Create { .. } => "create",
            JobsSubcommand::List => "list",
            JobsSubcommand::Delete { .. } => "delete",
        };

        info!(subcommand = subcommand_name, channel_id = %ctx.channel_id, user_id = %ctx.user_id, "jobs command received");
        let msg = match &self.subcommand {
            JobsSubcommand::Create {
                action,
                args,
                schedule,
            } => {
                let nj = NewJob {
                    action: action.clone(),
                    args: args.clone(),
                    schedule: schedule.clone(),
                    channel_id: ctx.channel_id,
                    created_by: ctx.user_id,
                };
                let j = ctx.job_repo.create(nj).await?;
                debug!(job_id = j.id, "job created successfully");
                CreateEmbed::new()
                    .title("✅ Job Created")
                    .field("ID", j.id.to_string(), true)
                    .field("Action", &j.action, true)
                    .field("Schedule", &j.schedule, true)
                    .field("Args", &j.args, false)
                    .color(0x00FF00)
            }
            JobsSubcommand::List => {
                let jobs = ctx.job_repo.list(ctx.channel_id).await?;
                let mut embed = CreateEmbed::new().title("📋 Jobs");
                debug!(count = jobs.len(), "listed jobs");
                if jobs.is_empty() {
                    embed = embed.description("No jobs found");
                } else {
                    let mut desc = String::new();
                    for j in jobs {
                        desc.push_str(&format!(
                            "`#{}` **{}** — `{}` — {}\n",
                            j.id,
                            j.action,
                            j.schedule,
                            if j.enabled {
                                "✅ enabled"
                            } else {
                                "❌ disabled"
                            }
                        ));
                    }
                    embed = embed.description(desc);
                }
                embed.color(0x0099FF)
            }
            JobsSubcommand::Delete { job_id } => {
                if ctx.job_repo.delete(*job_id, ctx.channel_id).await? {
                    debug!(job_id = job_id, "job deleted");
                    CreateEmbed::new()
                        .title("🗑️ Job Deleted")
                        .description(format!("Job #{} removed", job_id))
                        .color(0xFF0000)
                } else {
                    debug!(job_id = job_id, "job not found for deletion");
                    CreateEmbed::new()
                        .title("❌ Not Found")
                        .description(format!("Job #{} does not exist in this channel", job_id))
                        .color(0xFF8800)
                }
            }
        };
        info!(subcommand = subcommand_name, "jobs command completed");
        Ok(CreateInteractionResponse::Message(
            CreateInteractionResponseMessage::new()
                .embed(msg)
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
