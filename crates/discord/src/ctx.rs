use std::sync::Arc;

use disco_core::{ChannelId, JobRepo, UserId};

pub struct CommandCtx {
    pub(crate) channel_id: ChannelId,
    pub(crate) user_id: UserId,
    pub(crate) job_repo: Arc<dyn JobRepo>,
}
