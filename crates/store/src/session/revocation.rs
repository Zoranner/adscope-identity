use sea_orm::{ConnectionTrait, Statement, TransactionTrait};

use super::rows::{insert_audit, row_to_session};
use super::{NewAuditEvent, SessionRecord, SessionStore};
use crate::oidc::{BackchannelTaskRecord, grants::revoke_grants_matching};
use crate::sql::{bind_placeholders, exec};

const SESSION_SELECT: &str = "SELECT sid, token_hash, issuer, person_id, auth_time, \
    last_seen_at, idle_expires_at, absolute_expires_at, security_version, acr, amr, \
    csrf_token, revoked_at FROM sessions";

impl SessionStore {
    pub async fn revoke_session_with_oidc(
        &self,
        issuer: &str,
        sid: &str,
        now: i64,
        audit: Option<&NewAuditEvent>,
        tasks: &[BackchannelTaskRecord],
    ) -> anyhow::Result<Option<SessionRecord>> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let row = transaction
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    &format!(
                        "{SESSION_SELECT} WHERE issuer = ? AND sid = ? AND revoked_at IS NULL \
                         FOR UPDATE"
                    ),
                ),
                [issuer.into(), sid.into()],
            ))
            .await?;
        let Some(row) = row else {
            transaction.rollback().await?;
            return Ok(None);
        };
        let mut record = row_to_session(row)?;
        exec(
            &transaction,
            "UPDATE sessions SET revoked_at = ? \
             WHERE issuer = ? AND sid = ? AND revoked_at IS NULL",
            vec![now.into(), issuer.into(), sid.into()],
        )
        .await?;
        revoke_grants_matching(
            &transaction,
            "issuer = ? AND session_sid = ?",
            vec![issuer.into(), sid.into()],
            now,
        )
        .await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, audit).await?;
        }
        insert_tasks(&transaction, tasks).await?;
        transaction.commit().await?;
        record.revoked_at = Some(now);
        Ok(Some(record))
    }

    pub async fn revoke_all_for_person_with_oidc(
        &self,
        person_id: &str,
        now: i64,
        audit: Option<&NewAuditEvent>,
        tasks: &[BackchannelTaskRecord],
    ) -> anyhow::Result<Vec<SessionRecord>> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let rows = transaction
            .query_all_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    &format!(
                        "{SESSION_SELECT} WHERE person_id = ? AND revoked_at IS NULL FOR UPDATE"
                    ),
                ),
                [person_id.into()],
            ))
            .await?;
        let sessions = rows
            .into_iter()
            .map(row_to_session)
            .collect::<anyhow::Result<Vec<_>>>()?;
        if !sessions.is_empty() {
            exec(
                &transaction,
                "UPDATE sessions SET revoked_at = ? WHERE person_id = ? AND revoked_at IS NULL",
                vec![now.into(), person_id.into()],
            )
            .await?;
        }
        revoke_grants_matching(&transaction, "person_id = ?", vec![person_id.into()], now).await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, audit).await?;
        }
        insert_tasks(&transaction, tasks).await?;
        transaction.commit().await?;
        Ok(sessions)
    }
}

async fn insert_tasks<C: ConnectionTrait>(
    connection: &C,
    tasks: &[BackchannelTaskRecord],
) -> anyhow::Result<()> {
    for task in tasks {
        exec(
            connection,
            "INSERT INTO backchannel_tasks \
             (id, issuer, client_id, sid, person_id, logout_token, uri, attempts, \
              next_attempt_at, delivered_at, last_error) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT (issuer, client_id, sid) DO NOTHING",
            vec![
                task.id.clone().into(),
                task.issuer.clone().into(),
                task.client_id.clone().into(),
                task.sid.clone().into(),
                task.person_id.clone().into(),
                task.logout_token.clone().into(),
                task.uri.clone().into(),
                (task.attempts as i64).into(),
                task.next_attempt_at.into(),
                task.delivered_at.into(),
                task.last_error.clone().into(),
            ],
        )
        .await?;
    }
    Ok(())
}
