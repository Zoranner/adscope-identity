use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use adscope_issuer::IssuerRegistry;
use adscope_protocol::{AdminRole, PasswordVerificationResult, PersonSecuritySnapshot, UserStatus};
use adscope_store::{AuditEventInput, Repository};
use async_trait::async_trait;
use serde_json::{Value, json};

use crate::{
    password::PasswordHashProvider,
    services::{IdentityApi, WebAuthnAuthentication},
    webauthn::{CHALLENGE_TTL_SECONDS, random_challenge, rp_id, verify_assertion},
};

pub(crate) struct IdentityService {
    repository: Repository,
    password_hash: Arc<dyn PasswordHashProvider>,
    issuers: Arc<IssuerRegistry>,
}

impl IdentityService {
    pub(crate) fn new(
        repository: Repository,
        password_hash: Arc<dyn PasswordHashProvider>,
        issuers: Arc<IssuerRegistry>,
    ) -> Self {
        Self {
            repository,
            password_hash,
            issuers,
        }
    }
}

#[async_trait]
impl IdentityApi for IdentityService {
    async fn verify_password(
        &self,
        username: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        let Some(user) = self.repository.get_user_by_username(username).await? else {
            return Ok(PasswordVerificationResult {
                authenticated: false,
                snapshot: None,
            });
        };
        if user.status != UserStatus::Active {
            return Ok(PasswordVerificationResult {
                authenticated: false,
                snapshot: None,
            });
        }
        let Some(credential) = self
            .repository
            .get_credential_record(&user.person_id)
            .await?
        else {
            return Ok(PasswordVerificationResult {
                authenticated: false,
                snapshot: None,
            });
        };
        if !self
            .password_hash
            .verify(password, &credential.password_verifier)
        {
            return Ok(PasswordVerificationResult {
                authenticated: false,
                snapshot: None,
            });
        }
        let snapshot = self
            .repository
            .get_security_snapshot(&user.person_id)
            .await?;
        Ok(PasswordVerificationResult {
            authenticated: true,
            snapshot: Some(snapshot),
        })
    }

    async fn verify_person_password(
        &self,
        person_id: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        let snapshot = self.repository.get_security_snapshot(person_id).await?;
        if !snapshot.exists || !snapshot.active {
            return Ok(PasswordVerificationResult {
                authenticated: false,
                snapshot: None,
            });
        }
        let Some(credential) = self.repository.get_credential_record(person_id).await? else {
            return Ok(PasswordVerificationResult {
                authenticated: false,
                snapshot: None,
            });
        };
        let authenticated = self
            .password_hash
            .verify(password, &credential.password_verifier);
        Ok(PasswordVerificationResult {
            authenticated,
            snapshot: authenticated.then_some(snapshot),
        })
    }

    async fn security_snapshot(&self, person_id: &str) -> anyhow::Result<PersonSecuritySnapshot> {
        self.repository.get_security_snapshot(person_id).await
    }

    async fn authorize_admin(
        &self,
        person_id: &str,
        role: AdminRole,
        scope_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        self.repository.has_role(person_id, role, scope_id).await
    }

    async fn webauthn_options(
        &self,
        person_id: &str,
        issuer: &str,
    ) -> anyhow::Result<Option<Value>> {
        if !self.issuers.contains(issuer) {
            return Ok(None);
        }
        let snapshot = self.repository.get_security_snapshot(person_id).await?;
        if !snapshot.exists || !snapshot.active {
            return Ok(None);
        }
        let credentials = self.repository.list_webauthn_credentials(person_id).await?;
        if credentials.is_empty() {
            return Ok(None);
        }
        let challenge = random_challenge()?;
        let stored = self
            .repository
            .create_webauthn_challenge(
                person_id,
                issuer,
                "authentication",
                &challenge,
                CHALLENGE_TTL_SECONDS,
            )
            .await?;
        let rp_id = rp_id(issuer)?;
        let allow_credentials = credentials
            .into_iter()
            .map(|credential| {
                json!({
                    "type": "public-key",
                    "id": credential.credential_id,
                })
            })
            .collect::<Vec<_>>();
        Ok(Some(json!({
            "challenge_id": stored.challenge_id,
            "publicKey": {
                "challenge": stored.challenge,
                "rpId": rp_id,
                "allowCredentials": allow_credentials,
                "timeout": CHALLENGE_TTL_SECONDS * 1000,
                "userVerification": "required",
            }
        })))
    }

    async fn webauthn_complete(
        &self,
        issuer: &str,
        challenge_id: &str,
        credential_id: &str,
        client_data_json: &str,
        authenticator_data: &str,
        signature: &str,
    ) -> anyhow::Result<Option<WebAuthnAuthentication>> {
        if !self.issuers.contains(issuer) {
            return Ok(None);
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or_default();
        let Some(challenge) = self
            .repository
            .consume_webauthn_challenge_for_purpose(challenge_id, issuer, "authentication", now)
            .await?
        else {
            return Ok(None);
        };
        let Some(record) = self
            .repository
            .get_webauthn_credential(&challenge.person_id, credential_id)
            .await?
        else {
            return Ok(None);
        };
        let Ok(verified) = verify_assertion(
            &record,
            &challenge.challenge,
            &challenge.issuer,
            client_data_json,
            authenticator_data,
            signature,
        ) else {
            return Ok(None);
        };
        self.repository
            .update_webauthn_credential_counter(&record.credential_id, verified.sign_count, now)
            .await?;
        let snapshot = self
            .repository
            .get_security_snapshot(&challenge.person_id)
            .await?;
        if !snapshot.exists || !snapshot.active {
            return Ok(None);
        }
        let _ = self
            .repository
            .append_audit_event(AuditEventInput {
                issuer: Some(challenge.issuer.clone()),
                actor_person_id: Some(challenge.person_id.clone()),
                actor_client_id: None,
                action: "webauthn.authenticated".to_string(),
                outcome: "success".to_string(),
                reason_code: None,
                correlation_id: None,
                target: Some(record.credential_id.clone()),
                metadata: None,
            })
            .await;
        Ok(Some(WebAuthnAuthentication {
            person_id: challenge.person_id,
            security_version: snapshot.security_version,
            auth_time: now.max(0) as u64,
        }))
    }
}
