use sea_orm::{ConnectionTrait, Statement, TransactionTrait};

use super::rows::{insert_audit, insert_session, row_to_session};
use super::{NewAuditEvent, ReauthUpdate, SessionRecord, SessionStore};
use crate::sql::bind_placeholders;

impl SessionStore {
    pub async fn create_session_with_audit(
        &self,
        record: &SessionRecord,
        audit: &NewAuditEvent,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        insert_session(&transaction, record).await?;
        insert_audit(&transaction, audit).await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn find_by_token_hash(
        &self,
        token_hash: &str,
    ) -> anyhow::Result<Option<SessionRecord>> {
        let backend = self.db.get_database_backend();
        let row = self
            .db
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT sid, token_hash, issuer, person_id, auth_time, last_seen_at, \
                     idle_expires_at, absolute_expires_at, security_version, acr, amr, \
                     csrf_token, revoked_at FROM sessions WHERE token_hash = ?",
                ),
                [token_hash.into()],
            ))
            .await?;
        row.map(row_to_session).transpose()
    }

    pub async fn find_by_sid(&self, sid: &str) -> anyhow::Result<Option<SessionRecord>> {
        let backend = self.db.get_database_backend();
        let row = self
            .db
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT sid, token_hash, issuer, person_id, auth_time, last_seen_at, \
                     idle_expires_at, absolute_expires_at, security_version, acr, amr, \
                     csrf_token, revoked_at FROM sessions WHERE sid = ?",
                ),
                [sid.into()],
            ))
            .await?;
        row.map(row_to_session).transpose()
    }

    pub async fn update_activity(
        &self,
        sid: &str,
        last_seen_at: i64,
        idle_expires_at: i64,
    ) -> anyhow::Result<()> {
        let backend = self.db.get_database_backend();
        self.db
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "UPDATE sessions SET last_seen_at = ?, idle_expires_at = ? \
                     WHERE sid = ? AND revoked_at IS NULL",
                ),
                [last_seen_at.into(), idle_expires_at.into(), sid.into()],
            ))
            .await?;
        Ok(())
    }

    pub async fn update_reauth(&self, update: &ReauthUpdate<'_>) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let result = transaction
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "UPDATE sessions SET auth_time = ?, acr = ?, amr = ?, security_version = ?, \
                     csrf_token = ? WHERE sid = ? AND revoked_at IS NULL AND security_version = ?",
                ),
                [
                    update.auth_time.into(),
                    update.acr.into(),
                    serde_json::to_string(update.amr)?.into(),
                    (update.security_version as i64).into(),
                    update.csrf_token.into(),
                    update.sid.into(),
                    (update.expected_security_version as i64).into(),
                ],
            ))
            .await?;
        if result.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(false);
        }
        insert_audit(&transaction, update.audit).await?;
        transaction.commit().await?;
        Ok(true)
    }

    pub async fn purge_expired(&self, now: i64) -> anyhow::Result<u64> {
        let backend = self.db.get_database_backend();
        let result = self
            .db
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "DELETE FROM sessions WHERE absolute_expires_at < ? OR revoked_at IS NOT NULL",
                ),
                [now.into()],
            ))
            .await?;
        Ok(result.rows_affected())
    }

    pub async fn append_audit_event(&self, event: &NewAuditEvent) -> anyhow::Result<()> {
        insert_audit(&self.db, event).await
    }
}
