pub(crate) mod client;
pub(crate) mod error;
pub(crate) mod routes;

use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use adscope_protocol::SessionContext;
use adscope_store::session::{NewAuditEvent, SessionRecord, SessionStore};
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{TryRngCore, rngs::OsRng};
use sha2::{Digest, Sha256};

use crate::services::{IdentityApi, OidcRevoker, SessionApi};

pub(crate) use routes::routes;

pub(crate) fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

fn random_bytes(len: usize) -> anyhow::Result<Vec<u8>> {
    let mut bytes = vec![0_u8; len];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|error| anyhow::anyhow!("operating system random source unavailable: {error}"))?;
    Ok(bytes)
}

pub(crate) fn random_urlsafe(len: usize) -> anyhow::Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes(len)?))
}

pub(crate) fn sha256_token(value: &str) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(value.as_bytes())))
}

pub(crate) fn session_context(record: &SessionRecord) -> SessionContext {
    SessionContext {
        sid: record.sid.clone(),
        issuer: record.issuer.clone(),
        person_id: record.person_id.clone(),
        auth_time: record.auth_time.max(0) as u64,
        acr: record.acr.clone(),
        amr: record.amr.clone(),
        security_version: record.security_version,
        csrf_token: record.csrf_token.clone(),
    }
}

pub(crate) async fn validate_record_with(
    store: &SessionStore,
    identity: &Arc<dyn IdentityApi>,
    idle_ttl_seconds: u64,
    oidc_revoker: &Arc<dyn OidcRevoker>,
    record: Option<SessionRecord>,
    issuer: &str,
) -> anyhow::Result<Option<(SessionRecord, SessionContext)>> {
    let Some(mut record) = record else {
        return Ok(None);
    };
    if record.issuer != issuer {
        return Ok(None);
    }
    let now = now_unix_seconds();
    if record.revoked_at.is_some()
        || now > record.idle_expires_at
        || now > record.absolute_expires_at
    {
        return Ok(None);
    }
    let snapshot = identity.security_snapshot(&record.person_id).await?;
    if !snapshot.exists || !snapshot.active || snapshot.security_version != record.security_version
    {
        let tasks = oidc_revoker
            .session_revocation_tasks(&record.issuer, &record.sid, now)
            .await
            .unwrap_or_default();
        let _ = store
            .revoke_session_with_oidc(&record.issuer, &record.sid, now, None, &tasks)
            .await;
        return Ok(None);
    }
    let idle_expires_at = record
        .absolute_expires_at
        .min(now + idle_ttl_seconds as i64);
    store
        .update_activity(&record.sid, now, idle_expires_at)
        .await?;
    record.last_seen_at = now;
    record.idle_expires_at = idle_expires_at;
    let context = session_context(&record);
    Ok(Some((record, context)))
}

pub struct StoreSessionService {
    store: SessionStore,
    idle_ttl_seconds: u64,
    identity: Arc<dyn IdentityApi>,
    oidc_revoker: Arc<dyn OidcRevoker>,
}

impl StoreSessionService {
    pub fn new(
        store: SessionStore,
        idle_ttl_seconds: u64,
        identity: Arc<dyn IdentityApi>,
        oidc_revoker: Arc<dyn OidcRevoker>,
    ) -> Self {
        Self {
            store,
            idle_ttl_seconds,
            identity,
            oidc_revoker,
        }
    }
}

#[async_trait]
impl SessionApi for StoreSessionService {
    async fn validate_token(
        &self,
        issuer: &str,
        token: &str,
    ) -> anyhow::Result<Option<SessionContext>> {
        let record = self.store.find_by_token_hash(&sha256_token(token)).await?;
        let result = validate_record_with(
            &self.store,
            &self.identity,
            self.idle_ttl_seconds,
            &self.oidc_revoker,
            record,
            issuer,
        )
        .await?;
        Ok(result.map(|(_, context)| context))
    }

    async fn get_session(&self, sid: &str) -> anyhow::Result<Option<SessionContext>> {
        let record = self.store.find_by_sid(sid).await?;
        let Some(issuer) = record.as_ref().map(|record| record.issuer.clone()) else {
            return Ok(None);
        };
        let result = validate_record_with(
            &self.store,
            &self.identity,
            self.idle_ttl_seconds,
            &self.oidc_revoker,
            record,
            &issuer,
        )
        .await?;
        Ok(result.map(|(_, context)| context))
    }

    async fn revoke_session(&self, issuer: &str, sid: &str) -> anyhow::Result<()> {
        let now = now_unix_seconds();
        let tasks = self
            .oidc_revoker
            .session_revocation_tasks(issuer, sid, now)
            .await?;
        let _ = self
            .store
            .revoke_session_with_oidc(
                issuer,
                sid,
                now,
                Some(&NewAuditEvent {
                    occurred_at: now,
                    issuer: Some(issuer.to_string()),
                    actor_person_id: None,
                    action: "session.revoked".to_string(),
                    outcome: "success".to_string(),
                    reason_code: Some("internal_request".to_string()),
                    target: Some(sid.to_string()),
                }),
                &tasks,
            )
            .await?;
        Ok(())
    }

    async fn revoke_person(&self, person_id: &str) -> anyhow::Result<()> {
        let now = now_unix_seconds();
        let tasks = self
            .oidc_revoker
            .person_revocation_tasks(person_id, now)
            .await?;
        let _ = self
            .store
            .revoke_all_for_person_with_oidc(
                person_id,
                now,
                Some(&NewAuditEvent {
                    occurred_at: now,
                    issuer: None,
                    actor_person_id: None,
                    action: "session.revoked_all".to_string(),
                    outcome: "success".to_string(),
                    reason_code: Some("security_version_changed".to_string()),
                    target: Some(person_id.to_string()),
                }),
                &tasks,
            )
            .await?;
        Ok(())
    }
}
