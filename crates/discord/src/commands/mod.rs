pub mod help;
pub mod jobs;
pub mod ping;

use std::vec;

use serenity::all::{CommandData, CreateCommand, CreateInteractionResponse};

use crate::{
    commands::{help::Help, jobs::Jobs, ping::Ping},
    ctx::CommandCtx,
};
use disco_core::AppError;

use tracing::info;

pub const ALL: &[(&str, &str)] = &[
    (Help::NAME, Help::DESCRIPTION),
    (Ping::NAME, Ping::DESCRIPTION),
    (Jobs::NAME, Jobs::DESCRIPTION),
];

pub async fn dispatch(
    d: &CommandData,
    c: CommandCtx,
) -> Result<CreateInteractionResponse, AppError> {
    info!("got command: {:?}", d.name);

    match d.name.as_str() {
        Ping::NAME => Ping::try_from(d)?.execute(&c).await,
        Help::NAME => Help::try_from(d)?.execute(&c).await,
        Jobs::NAME => Jobs::try_from(d)?.execute(&c).await,
        x => Err(AppError::UnknownCommand(x.to_string())),
    }
}

pub fn register_all() -> Vec<CreateCommand> {
    vec![Ping::register(), Help::register(), Jobs::register()]
}

pub trait Command {
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    fn execute(
        &self,
        c: &CommandCtx,
    ) -> impl std::future::Future<Output = Result<CreateInteractionResponse, AppError>> + Send;
    fn register() -> CreateCommand {
        CreateCommand::new(Self::NAME).description(Self::DESCRIPTION)
    }
}
