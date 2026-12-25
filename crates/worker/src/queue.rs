//! The job queue, stored in Postgres.

use std::time::Duration;

use anyhow::{Context, Result};
use db::CrateName;
use sqlx::PgPool;
use verifier::Report;

/// Extra time on a lease, to store the result of a job that ran until its timeout.
const LEASE_MARGIN: Duration = Duration::from_secs(60);

/// What does the checking. Results from different ones are kept apart.
#[derive(Debug, Clone)]
pub struct Checker {
    pub validator: String,
    pub toolchain: String,
    pub env_rev: i32,
}

/// A claimed job.
#[derive(Debug, Clone)]
pub struct Job {
    pub id: i64,
    /// Which attempt this is, from 1. Also proves that we hold the lease: if
    /// the job was given to someone else, the number went up.
    pub attempt: i32,
    pub name: CrateName,
    pub version: String,
    pub checksum: String,
}

/// The jobs for one [`Checker`].
pub struct Queue {
    pool: PgPool,
    checker: Checker,
    lease: Duration,
    max_attempts: i32,
}

impl Queue {
    pub fn new(pool: PgPool, checker: Checker, job_timeout: Duration, max_attempts: u16) -> Self {
        Self {
            pool,
            checker,
            lease: job_timeout + LEASE_MARGIN,
            max_attempts: max_attempts.into(),
        }
    }

    /// Create the jobs that are missing. Returns how many.
    pub async fn enqueue(&self) -> Result<u64> {
        let result = sqlx::query!(
            "INSERT INTO job (version_id, kind, validator, toolchain, env_rev)
             SELECT v.id, 'verify', $1, $2, $3
             FROM version v
             WHERE NOT EXISTS (
                 SELECT FROM job j
                 WHERE j.version_id = v.id AND j.kind = 'verify'
                   AND j.validator = $1 AND j.toolchain = $2 AND j.env_rev = $3
             )
             ON CONFLICT DO NOTHING",
            self.checker.validator,
            self.checker.toolchain,
            self.checker.env_rev,
        )
        .execute(&self.pool)
        .await
        .context("creating jobs")?;
        Ok(result.rows_affected())
    }

    /// Take the next job, if there is one.
    pub async fn claim(&self) -> Result<Option<Job>> {
        sqlx::query_as!(
            Job,
            r#"WITH next AS MATERIALIZED (
                 SELECT id FROM job
                 WHERE status = 'queued' AND run_after <= now() AND kind = 'verify'
                   AND validator = $1 AND toolchain = $2 AND env_rev = $3
                 ORDER BY run_after, id
                 LIMIT 1
                 FOR UPDATE SKIP LOCKED
             )
             UPDATE job
             SET status = 'running',
                 attempts = attempts + 1,
                 lease_expires_at = now() + make_interval(secs => $4)
             FROM next, version v, crate c
             WHERE job.id = next.id AND v.id = job.version_id AND c.id = v.crate_id
             RETURNING job.id, job.attempts AS attempt, c.name, v.version, v.checksum"#,
            self.checker.validator,
            self.checker.toolchain,
            self.checker.env_rev,
            self.lease.as_secs_f64(),
        )
        .fetch_optional(&self.pool)
        .await
        .context("claiming job")
    }

    /// Store the report and mark the job done. Returns `false`, and stores
    /// nothing, if we no longer hold the job.
    pub async fn complete(&self, job: &Job, report: &Report) -> Result<bool> {
        let mut tx = self.pool.begin().await.context("starting transaction")?;
        let updated = sqlx::query!(
            "UPDATE job
             SET status = 'done', lease_expires_at = NULL, last_error = NULL, finished_at = now()
             WHERE id = $1 AND attempts = $2 AND status = 'running'",
            job.id,
            job.attempt,
        )
        .execute(&mut *tx)
        .await
        .context("marking job done")?;
        if updated.rows_affected() == 0 {
            return Ok(false);
        }

        // Its serialized name is the one the table allows.
        let outcome = serde_json::to_value(report.outcome).context("serializing outcome")?;
        let source = report.source.as_ref();
        sqlx::query!(
            "INSERT INTO verify_result (job_id, outcome, repository, source_commit, path_in_vcs)
             VALUES ($1, $2, $3, $4, $5)",
            job.id,
            outcome.as_str().context("outcome is not a string")?,
            source.map(|s| s.repository.as_str()),
            source.map(|s| s.commit.as_str()),
            source.map(|s| s.path_in_vcs.as_str()),
        )
        .execute(&mut *tx)
        .await
        .context("inserting result")?;

        let files = serde_json::to_string(&report.files).context("serializing files")?;
        sqlx::query!(
            r#"INSERT INTO verify_file
                 (job_id, path, published_sha256, source_sha256, changed_values)
             SELECT $1, path, published_sha256, source_sha256, "values"
             FROM jsonb_to_recordset($2::text::jsonb)
                 AS f(path text, published_sha256 text, source_sha256 text, "values" jsonb)"#,
            job.id,
            files,
        )
        .execute(&mut *tx)
        .await
        .context("inserting files")?;

        tx.commit().await.context("committing result")?;
        Ok(true)
    }

    /// Record that this attempt failed. The job is queued again after a delay
    /// (1 minute, then 4, then 16 and so on), or marked failed if this was the
    /// last attempt.
    pub async fn fail(&self, job: &Job, error: &str) -> Result<()> {
        sqlx::query!(
            "UPDATE job
             SET status = (CASE WHEN attempts < $3 THEN 'queued' ELSE 'failed' END)::job_status,
                 finished_at = CASE WHEN attempts < $3 THEN NULL ELSE now() END,
                 run_after = now() + interval '1 minute' * power(4, least(attempts, 6) - 1),
                 lease_expires_at = NULL,
                 last_error = $4
             WHERE id = $1 AND attempts = $2 AND status = 'running'",
            job.id,
            job.attempt,
            self.max_attempts,
            error,
        )
        .execute(&self.pool)
        .await
        .context("recording failure")?;
        Ok(())
    }

    /// Queue jobs whose worker disappeared again, or mark them failed if they
    /// have no attempts left. Returns how many.
    pub async fn recover(&self) -> Result<u64> {
        let result = sqlx::query!(
            "UPDATE job
             SET status = (CASE WHEN attempts < $1 THEN 'queued' ELSE 'failed' END)::job_status,
                 finished_at = CASE WHEN attempts < $1 THEN NULL ELSE now() END,
                 run_after = now(),
                 lease_expires_at = NULL,
                 last_error = 'lease expired'
             WHERE status = 'running' AND lease_expires_at < now()",
            self.max_attempts,
        )
        .execute(&self.pool)
        .await
        .context("recovering expired jobs")?;
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use verifier::{FileDiff, Outcome, Source, ValueDiff};

    use super::*;

    /// A queue on a database with two versions, and their jobs.
    async fn queue(pool: &PgPool) -> Queue {
        sqlx::raw_sql(
            "INSERT INTO crate (name) VALUES ('demo');
             INSERT INTO version (crate_id, version, checksum, published_at)
             SELECT id, v, 'abc', now() FROM crate, unnest(ARRAY['1.0.0', '1.0.1']) AS v",
        )
        .execute(pool)
        .await
        .unwrap();
        let queue = with_env_rev(pool, 1);
        assert_eq!(queue.enqueue().await.unwrap(), 2);
        queue
    }

    fn with_env_rev(pool: &PgPool, env_rev: i32) -> Queue {
        let checker = Checker {
            validator: "noop".to_owned(),
            toolchain: "cargo 1.0.0".to_owned(),
            env_rev,
        };
        Queue::new(pool.clone(), checker, Duration::from_secs(60), 2)
    }

    async fn claim(queue: &Queue) -> Option<Job> {
        queue.claim().await.unwrap()
    }

    async fn status(pool: &PgPool, job: &Job) -> String {
        sqlx::query_scalar("SELECT status::text FROM job WHERE id = $1")
            .bind(job.id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn run(pool: &PgPool, sql: &'static str) {
        sqlx::raw_sql(sql).execute(pool).await.unwrap();
    }

    #[sqlx::test(migrations = "../db/migrations")]
    async fn enqueue_only_creates_missing_jobs(pool: PgPool) {
        let queue = queue(&pool).await;
        assert_eq!(queue.enqueue().await.unwrap(), 0);
        assert_eq!(with_env_rev(&pool, 2).enqueue().await.unwrap(), 2);
    }

    #[sqlx::test(migrations = "../db/migrations")]
    async fn each_job_is_claimed_once(pool: PgPool) {
        let queue = queue(&pool).await;
        let (a, b) = tokio::join!(claim(&queue), claim(&queue));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_ne!(a.id, b.id);
        assert_eq!((a.name.as_str(), a.attempt), ("demo", 1));
        assert!(claim(&queue).await.is_none());
    }

    #[sqlx::test(migrations = "../db/migrations")]
    async fn only_claims_own_jobs(pool: PgPool) {
        queue(&pool).await;
        assert!(claim(&with_env_rev(&pool, 2)).await.is_none());
    }

    #[sqlx::test(migrations = "../db/migrations")]
    async fn complete_stores_the_report(pool: PgPool) {
        let queue = queue(&pool).await;
        let job = claim(&queue).await.unwrap();
        let report = Report {
            outcome: Outcome::Mismatch,
            source: Some(Source {
                repository: "https://example.com/a".to_owned(),
                commit: "123".to_owned(),
                path_in_vcs: String::new(),
            }),
            files: vec![FileDiff {
                path: "Cargo.toml".to_owned(),
                published_sha256: Some("aa".to_owned()),
                source_sha256: None,
                values: vec![ValueDiff {
                    key: "a.b".to_owned(),
                    published: Some("1".to_owned()),
                    source: None,
                }],
            }],
        };
        assert!(queue.complete(&job, &report).await.unwrap());
        assert_eq!(status(&pool, &job).await, "done");

        let row: (String, String, String, Option<String>, String) = sqlx::query_as(
            "SELECT outcome, repository, path, source_sha256, changed_values->0->>'key'
             FROM verify_result JOIN verify_file USING (job_id)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let expected = (
            "mismatch",
            "https://example.com/a",
            "Cargo.toml",
            None,
            "a.b",
        );
        assert_eq!(
            (&*row.0, &*row.1, &*row.2, row.3.as_deref(), &*row.4),
            expected
        );
    }

    /// Every outcome has to be in the table's CHECK.
    #[sqlx::test(migrations = "../db/migrations")]
    async fn every_outcome_can_be_stored(pool: PgPool) {
        queue(&pool).await;
        let outcomes = [
            Outcome::Match,
            Outcome::Mismatch,
            Outcome::NoRepository,
            Outcome::RepositoryUnavailable,
            Outcome::NoVcsInfo,
            Outcome::CommitMissing,
            Outcome::PackageFailed,
        ];
        for (env_rev, outcome) in (10..).zip(outcomes) {
            let queue = with_env_rev(&pool, env_rev);
            queue.enqueue().await.unwrap();
            let job = claim(&queue).await.unwrap();
            let report = Report::new(outcome, None);
            assert!(queue.complete(&job, &report).await.unwrap());
        }
    }

    #[sqlx::test(migrations = "../db/migrations")]
    async fn failed_jobs_wait_and_then_give_up(pool: PgPool) {
        let queue = queue(&pool).await;
        run(
            &pool,
            "DELETE FROM job WHERE id = (SELECT max(id) FROM job)",
        )
        .await;

        let first = claim(&queue).await.unwrap();
        queue.fail(&first, "oops").await.unwrap();
        assert_eq!(status(&pool, &first).await, "queued");
        assert!(claim(&queue).await.is_none(), "should wait before retrying");

        run(&pool, "UPDATE job SET run_after = now()").await;
        let second = claim(&queue).await.unwrap();
        assert_eq!((second.id, second.attempt), (first.id, 2));
        queue.fail(&second, "oops").await.unwrap();
        assert_eq!(status(&pool, &second).await, "failed");
    }

    #[sqlx::test(migrations = "../db/migrations")]
    async fn a_lost_job_can_not_be_completed(pool: PgPool) {
        let queue = queue(&pool).await;
        let old = claim(&queue).await.unwrap();
        assert_eq!(queue.recover().await.unwrap(), 0);

        run(
            &pool,
            "UPDATE job SET lease_expires_at = now() - interval '1s' WHERE status = 'running'",
        )
        .await;
        assert_eq!(queue.recover().await.unwrap(), 1);
        claim(&queue).await.unwrap();
        let new = claim(&queue).await.unwrap();
        assert_eq!((new.id, new.attempt), (old.id, 2));

        let report = Report::new(Outcome::Match, None);
        assert!(!queue.complete(&old, &report).await.unwrap());
        assert!(queue.complete(&new, &report).await.unwrap());
    }
}
