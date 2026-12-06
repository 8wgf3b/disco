use serenity::all::{
    CreateInteractionResponse, CreateInteractionResponseMessage, GuildId, Interaction, Ready,
};
use serenity::async_trait;
use serenity::client::Context as Ctx;
use serenity::model::channel::Message;
use serenity::prelude::*;
use std::sync::Arc;

use disco_core::JobRepo;
use tracing::{debug, error, info, warn};

use crate::commands::{dispatch, register_all};
use crate::ctx::CommandCtx;

pub struct Handler {
    guild_id: GuildId,
    job_repo: Arc<dyn JobRepo>,
}

impl Handler {
    pub fn new(gid: u64, job_repo: Arc<dyn JobRepo>) -> Self {
        Self {
            guild_id: gid.into(),
            job_repo,
        }
    }
}

#[async_trait]
impl EventHandler for Handler {
    async fn message(&self, _ctx: Ctx, msg: Message) {
        debug!("{:?}", msg.content)
    }

    async fn ready(&self, ctx: Ctx, ready: Ready) {
        info!("Connected as {:?}", ready.user.name);
        match self.guild_id.set_commands(&ctx.http, register_all()).await {
            Ok(_) => info!("Commands registered"),
            Err(e) => error!("failed to register commands: {e}"),
        }
    }

    async fn interaction_create(&self, ctx: Ctx, interaction: Interaction) {
        if let Interaction::Command(cmd) = interaction {
            let channel_id = cmd.channel_id;
            let user_id = cmd.user.id;
            let response = match dispatch(
                &cmd.data,
                CommandCtx {
                    channel_id,
                    user_id,
                    job_repo: Arc::clone(&self.job_repo),
                },
            )
            .await
            {
                Ok(resp) => resp,
                Err(e) => {
                    warn!("command failed: {e:#}");
                    CreateInteractionResponse::Message(
                        CreateInteractionResponseMessage::new()
                            .content(e.to_string())
                            .ephemeral(true),
                    )
                }
            };
            let _ = cmd
                .create_response(&ctx.http, response)
                .await
                .inspect_err(|e| error!("failed to reply: {e}"));
        }
    }
}
