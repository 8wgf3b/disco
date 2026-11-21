use std::todo;

use async_trait::async_trait;
use disco_core::{AppError, ChannelId, Job, JobRepo, NewJob, UserId};
use sqlx::{SqlitePool, prelude::FromRow};

pub struct SqliteJobrepo {
    pool: SqlitePool,
}

impl SqliteJobrepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

/*
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    action   TEXT NOT NULL,
    args    TEXT NOT NULL,
    schedule TEXT NOT NULL,
    next_run_at INTEGER,
    channel_id INTEGER NOT NULL,
    created_by INTEGER NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
*/

#[derive(FromRow)]
struct JobRow {
    id: i64,
    action: String,
    args: String,
    schedule: String,
    next_run_at: Option<i64>,
    channel_id: i64,
    enabled: i64,
    created_at: i64,
    created_by: i64,
}

impl From<JobRow> for Job {
    fn from(value: JobRow) -> Self {
        Job {
            id: value.id,
            action: value.action,
            args: value.args,
            schedule: value.schedule,
            channel_id: ChannelId::new(value.channel_id as u64),
            created_by: UserId::new(value.created_by as u64),
            next_run_at: value.next_run_at,
            created_at: value.created_at,
            enabled: value.enabled != 0,
        }
    }
}

#[async_trait]
impl JobRepo for SqliteJobrepo {
    async fn create(&self, nj: NewJob) -> Result<Job, AppError> {
        todo!()
    }
    async fn list(&self, cid: &ChannelId) -> Result<Vec<Job>, AppError> {
        todo!()
    }
    async fn delete(&self, jid: i64, cid: &ChannelId) -> Result<bool, AppError> {
        todo!()
    }
}
