use sea_orm::{ConnectionTrait, Statement, TransactionTrait};

use super::SessionStore;
use crate::sql::bind_placeholders;

impl SessionStore {
    pub async fn login_limit_locked(&self, keys: &[String], now: i64) -> anyhow::Result<bool> {
        let backend = self.db.get_database_backend();
        for key in keys {
            let row = self
                .db
                .query_one_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(
                        backend,
                        "SELECT locked_until FROM login_limits WHERE limit_key = ?",
                    ),
                    [key.clone().into()],
                ))
                .await?;
            if let Some(row) = row {
                let locked_until: i64 = row.try_get("", "locked_until")?;
                if locked_until > now {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub async fn record_login_failure(
        &self,
        keys: &[String],
        now: i64,
        window_seconds: u64,
        max_failures: u64,
        lock_seconds: u64,
        max_lock_seconds: u64,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        for key in keys {
            transaction
                .execute_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(
                        backend,
                        "INSERT INTO login_limits \
                         (limit_key, failed_count, window_started_at, locked_until) \
                         VALUES (?, 0, ?, 0) ON CONFLICT (limit_key) DO NOTHING",
                    ),
                    [key.clone().into(), now.into()],
                ))
                .await?;
            let existing = transaction
                .query_one_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(
                        backend,
                        "SELECT failed_count, window_started_at, locked_until \
                         FROM login_limits WHERE limit_key = ? FOR UPDATE",
                    ),
                    [key.clone().into()],
                ))
                .await?;
            let row = existing.expect("login limit row is created before locking");
            let failed_count = row.try_get::<i64>("", "failed_count")?;
            let window_started_at = row.try_get::<i64>("", "window_started_at")?;
            let threshold = max_failures.max(1) as i64;
            let (failed_count, window_started_at) = if now.saturating_sub(window_started_at)
                > window_seconds as i64
                && failed_count < threshold
            {
                (1_i64, now)
            } else {
                (failed_count.saturating_add(1), window_started_at)
            };
            let locked_until = if failed_count >= threshold {
                let exponent = (failed_count - threshold).clamp(0, 6) as u32;
                let duration = lock_seconds
                    .saturating_mul(1_u64 << exponent)
                    .min(max_lock_seconds.max(lock_seconds));
                now.saturating_add(duration as i64)
            } else {
                0
            };
            transaction
                .execute_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(
                        backend,
                        "UPDATE login_limits SET failed_count = ?, window_started_at = ?, \
                         locked_until = ? WHERE limit_key = ?",
                    ),
                    [
                        failed_count.into(),
                        window_started_at.into(),
                        locked_until.into(),
                        key.clone().into(),
                    ],
                ))
                .await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn clear_login_limits(&self, keys: &[String]) -> anyhow::Result<()> {
        let backend = self.db.get_database_backend();
        for key in keys {
            self.db
                .execute_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(backend, "DELETE FROM login_limits WHERE limit_key = ?"),
                    [key.clone().into()],
                ))
                .await?;
        }
        Ok(())
    }
}
