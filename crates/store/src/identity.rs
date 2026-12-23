use std::time::{SystemTime, UNIX_EPOCH};

use adscope_protocol::{AdminRole, PersonSecuritySnapshot, User, UserStatus};
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseTransaction, DbBackend, EntityTrait, QueryOrder,
    Set, Statement, TransactionTrait,
};

use crate::{
    entities::{group, user, user_credential},
    models::{
        AuditEventInput, AuditEventRecord, PersonRoleRecord, UserCredentialInput,
        WebAuthnChallengeRecord, WebAuthnCredentialRecord, WebAuthnCredentialSummary,
    },
    repository::Repository,
    revision::{
        MAX_REVISION_ALLOCATION_ATTEMPTS, i64_to_u64_revision, try_allocate_credential_revision,
        try_allocate_directory_revision,
    },
    sql::bind_placeholders,
};

mod audit;
mod roles;
mod security;
mod webauthn;
fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) async fn ensure_security_version_in_tx(
    transaction: &DatabaseTransaction,
    person_id: &str,
) -> anyhow::Result<u64> {
    let backend = transaction.get_database_backend();
    transaction
        .execute_raw(Statement::from_sql_and_values(
            backend,
            bind_placeholders(
                backend,
                "INSERT INTO person_security (person_id, security_version) VALUES (?, 1) \
                 ON CONFLICT (person_id) DO NOTHING",
            ),
            [person_id.into()],
        ))
        .await?;
    load_security_version(transaction, backend, person_id).await
}

pub(crate) async fn increment_security_version_in_tx(
    transaction: &DatabaseTransaction,
    person_id: &str,
) -> anyhow::Result<u64> {
    let backend = transaction.get_database_backend();
    transaction
        .execute_raw(Statement::from_sql_and_values(
            backend,
            bind_placeholders(
                backend,
                "INSERT INTO person_security (person_id, security_version) VALUES (?, 2) \
                 ON CONFLICT (person_id) DO UPDATE \
                 SET security_version = person_security.security_version + 1",
            ),
            [person_id.into()],
        ))
        .await?;
    load_security_version(transaction, backend, person_id).await
}

async fn load_security_version<C: ConnectionTrait>(
    connection: &C,
    backend: DbBackend,
    person_id: &str,
) -> anyhow::Result<u64> {
    let row = connection
        .query_one_raw(Statement::from_sql_and_values(
            backend,
            bind_placeholders(
                backend,
                "SELECT security_version FROM person_security WHERE person_id = ?",
            ),
            [person_id.into()],
        ))
        .await?
        .ok_or_else(|| anyhow::anyhow!("security version is missing for {person_id}"))?;
    i64_to_u64_revision(row.try_get("", "security_version")?)
}

pub(crate) async fn insert_audit_event_in_tx(
    transaction: &DatabaseTransaction,
    event: &AuditEventInput,
) -> anyhow::Result<String> {
    let backend = transaction.get_database_backend();
    let id = uuid::Uuid::new_v4().to_string();
    let occurred_at = now_unix_seconds();
    transaction
        .execute_raw(Statement::from_sql_and_values(
            backend,
            bind_placeholders(
                backend,
                "INSERT INTO audit_events \
                 (id, occurred_at, issuer, actor_person_id, actor_client_id, action, outcome, \
                  reason_code, correlation_id, target, metadata) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            ),
            [
                id.clone().into(),
                occurred_at.into(),
                event.issuer.clone().into(),
                event.actor_person_id.clone().into(),
                event.actor_client_id.clone().into(),
                event.action.clone().into(),
                event.outcome.clone().into(),
                event.reason_code.clone().into(),
                event.correlation_id.clone().into(),
                event.target.clone().into(),
                event.metadata.clone().into(),
            ],
        ))
        .await?;
    Ok(id)
}
