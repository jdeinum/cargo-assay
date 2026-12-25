//! A cycle and its Postgres storage.

use anyhow::{Context, Result};
use crates_index_diff::gix::ObjectId;
use db::Version;
use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use sqlx::PgConnection;

/// The versions that changed in the index since the last cycle.
pub struct Cycle {
    /// Index commit this cycle runs up to.
    pub to: ObjectId,
    /// Versions published before this were skipped.
    pub published_after: Timestamp,
    pub versions: Vec<Version>,
}

impl Cycle {
    /// The index commit of the most recently stored cycle, if any.
    pub async fn last_commit(conn: &mut PgConnection) -> Result<Option<ObjectId>> {
        let commit = sqlx::query_scalar!("SELECT index_commit FROM cycle ORDER BY id DESC LIMIT 1")
            .fetch_optional(&mut *conn)
            .await
            .context("reading last cycle")?;
        commit
            .map(|c| ObjectId::from_hex(c.as_bytes()).context("parsing stored index commit"))
            .transpose()
    }

    /// Record this cycle, its versions, and their crates. Existing crates and
    /// versions are left as is. Returns the cycle's id.
    ///
    /// Pass a transaction (`&mut tx`) to make it atomic.
    pub async fn store(&self, conn: &mut PgConnection) -> Result<i64> {
        let (names, versions): (Vec<&str>, Vec<&str>) = self
            .versions
            .iter()
            .map(|v| (v.name.as_str(), v.version.as_str()))
            .unzip();

        let checksums: Vec<&str> = self.versions.iter().map(|v| v.checksum.as_str()).collect();
        let published: Vec<_> = self
            .versions
            .iter()
            .map(|v| v.published_at.to_sqlx())
            .collect();

        let cycle_id = sqlx::query_scalar!(
            "INSERT INTO cycle (index_commit, published_after)
             VALUES ($1, $2)
             RETURNING id",
            self.to.to_string(),
            self.published_after.to_sqlx() as _,
        )
        .fetch_one(&mut *conn)
        .await
        .context("inserting cycle")?;

        sqlx::query!(
            "INSERT INTO crate (name)
             SELECT DISTINCT name FROM unnest($1::text[]) AS t(name)
             ON CONFLICT (name) DO NOTHING",
            &names as &[&str],
        )
        .execute(&mut *conn)
        .await
        .context("inserting crates")?;

        sqlx::query!(
            "INSERT INTO version (crate_id, version, checksum, published_at)
             SELECT c.id, t.version, t.checksum, t.published_at
             FROM unnest($1::text[], $2::text[], $3::text[], $4::timestamptz[])
                 AS t(name, version, checksum, published_at)
             JOIN crate c ON c.name = t.name
             ON CONFLICT (crate_id, version) DO NOTHING",
            &names as &[&str],
            &versions as &[&str],
            &checksums as &[&str],
            &published as _,
        )
        .execute(&mut *conn)
        .await
        .context("inserting versions")?;

        sqlx::query!(
            "INSERT INTO cycle_version (cycle_id, version_id)
             SELECT $1, v.id
             FROM unnest($2::text[], $3::text[]) AS t(name, version)
             JOIN crate c ON c.name = t.name
             JOIN version v ON v.crate_id = c.id AND v.version = t.version
             ON CONFLICT DO NOTHING",
            cycle_id,
            &names as &[&str],
            &versions as &[&str],
        )
        .execute(&mut *conn)
        .await
        .context("linking versions to cycle")?;

        Ok(cycle_id)
    }
}
