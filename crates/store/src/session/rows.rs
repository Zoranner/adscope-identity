use sea_orm::{ConnectionTrait, Statement};

use super::{NewAuditEvent, SessionRecord};
use crate::sql::bind_placeholders;

fn random_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub(super) fn row_to_session(row: sea_orm::QueryResult) -> anyhow::Result<SessionRecord> {
    let amr_text: String = row.try_get("", "amr")?;
    let security_version: i64 = row.try_get("", "security_version")?;
    Ok(SessionRecord {
        sid: row.try_get("", "sid")?,
        token_hash: row.try_get("", "token_hash")?,
        issuer: row.try_get("", "issuer")?,
        person_id: row.try_get("", "person_id")?,
        auth_time: row.try_get("", "auth_time")?,
        last_seen_at: row.try_get("", "last_seen_at")?,
        idle_expires_at: row.try_get("", "idle_expires_at")?,
        absolute_expires_at: row.try_get("", "absolute_expires_at")?,
        security_version: security_version.max(0) as u64,
        acr: row.try_get("", "acr")?,
        amr: serde_json::from_str(&amr_text)?,
        csrf_token: row.try_get("", "csrf_token")?,
        revoked_at: row.try_get("", "revoked_at")?,
    })
}
pub(super) async fn insert_session<C: ConnectionTrait>(
    connection: &C,
    record: &SessionRecord,
) -> anyhow::Result<()> {
    let backend = connection.get_database_backend();
    connection
        .execute_raw(Statement::from_sql_and_values(
            backend,
            bind_placeholders(
                backend,
                "INSERT INTO sessions \
                 (sid, token_hash, issuer, person_id, auth_time, last_seen_at, \
                  idle_expires_at, absolute_expires_at, security_version, acr, amr, \
                  csrf_token, revoked_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            ),
            [
                record.sid.clone().into(),
                record.token_hash.clone().into(),
                record.issuer.clone().into(),
                record.person_id.clone().into(),
                record.auth_time.into(),
                record.last_seen_at.into(),
                record.idle_expires_at.into(),
                record.absolute_expires_at.into(),
                (record.security_version as i64).into(),
                record.acr.clone().into(),
                serde_json::to_string(&record.amr)?.into(),
                record.csrf_token.clone().into(),
                record.revoked_at.into(),
            ],
        ))
        .await?;
    Ok(())
}

pub(super) async fn insert_audit<C: ConnectionTrait>(
    connection: &C,
    event: &NewAuditEvent,
) -> anyhow::Result<()> {
    let backend = connection.get_database_backend();
    connection
        .execute_raw(Statement::from_sql_and_values(
            backend,
            bind_placeholders(
                backend,
                "INSERT INTO audit_events \
                 (id, occurred_at, issuer, actor_person_id, actor_client_id, action, outcome, \
                  reason_code, correlation_id, target, metadata) \
                 VALUES (?, ?, ?, ?, NULL, ?, ?, ?, NULL, ?, NULL)",
            ),
            [
                random_id().into(),
                event.occurred_at.into(),
                event.issuer.clone().into(),
                event.actor_person_id.clone().into(),
                event.action.clone().into(),
                event.outcome.clone().into(),
                event.reason_code.clone().into(),
                event.target.clone().into(),
            ],
        ))
        .await?;
    Ok(())
}
