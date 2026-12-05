use async_trait::async_trait;
use disco_core::{AppError, ChannelId, Job, JobRepo, NewJob, UserId};
use sqlx::{SqlitePool, prelude::FromRow, query, query_as};
use tracing::debug;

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
        let row: JobRow = query_as("INSERT INTO jobs (action, args, schedule, channel_id, created_by) VALUES (?, ?, ?, ?, ?) RETURNING *")
            .bind(&nj.action)
            .bind(&nj.args)
            .bind(&nj.schedule)
            .bind(i64::from(nj.channel_id))
            .bind(i64::from(nj.created_by))
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Storage(Box::new(e)))?;
        debug!(job_id = row.id, channel_id = row.channel_id, action = %row.action, "job created");
        Ok(row.into())
    }
    async fn list(&self, cid: ChannelId) -> Result<Vec<Job>, AppError> {
        let rows: Vec<JobRow> = query_as("SELECT * FROM jobs WHERE channel_id = ? ORDER BY id")
            .bind(i64::from(cid))
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(Box::new(e)))?;
        debug!(channel_id = i64::from(cid), "{} jobs found", rows.len());
        Ok(rows.into_iter().map(|r| r.into()).collect())
    }
    async fn delete(&self, jid: i64, cid: ChannelId) -> Result<bool, AppError> {
        let res = query("DELETE from jobs where id = ? AND channel_id = ?")
            .bind(jid)
            .bind(i64::from(cid))
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(Box::new(e)))?;
        debug!(
            job_id = jid,
            channel_id = i64::from(cid),
            deleted = res.rows_affected(),
            "job delete"
        );
        Ok(res.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use std::assert_eq;

    use sqlx::{migrate, sqlite::SqlitePoolOptions};

    use super::*;

    async fn repo() -> SqliteJobrepo {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let m = migrate!();
        //println!("migrations found: {}", m.migrations.len());
        m.run(&pool).await.unwrap();
        SqliteJobrepo::new(pool)
    }

    fn njg() -> NewJob {
        let x = "dummy string".to_string();
        NewJob {
            action: x.clone(),
            args: x.clone(),
            schedule: x.clone(),
            channel_id: 100.into(),
            created_by: 999.into(),
        }
    }

    #[tokio::test]
    async fn create_then_list() {
        let repo = repo().await;
        let job = repo.create(njg()).await.unwrap();
        let jobs = repo.list(ChannelId::new(100)).await.unwrap();
        assert_eq!(1, jobs.len());
        assert_eq!(jobs[0].enabled, job.enabled);
        assert_eq!(jobs[0].next_run_at, job.next_run_at);
    }

    #[tokio::test]
    async fn create_delete_list() {
        let repo = repo().await;
        let job = repo.create(njg()).await.unwrap();
        let res = repo.delete(job.id, job.channel_id).await;
        assert!(res.unwrap());
        let jobs = repo.list(ChannelId::new(100)).await.unwrap();
        assert_eq!(0, jobs.len());
    }

    #[tokio::test]
    async fn empty_list() {
        let repo = repo().await;
        let jobs = repo.list(ChannelId::new(100)).await.unwrap();
        assert_eq!(0, jobs.len());
    }

    #[tokio::test]
    async fn wrong_delete() {
        let repo = repo().await;
        let job = repo.create(njg()).await.unwrap();
        let res = repo.delete(job.id, 101.into()).await;
        assert!(!res.unwrap());
    }
}
