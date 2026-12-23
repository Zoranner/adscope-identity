use adscope_protocol::{
    AdminRole, PasswordVerificationResult, PersonSecuritySnapshot, SessionContext,
};
use adscope_store::oidc::BackchannelTaskRecord;
use async_trait::async_trait;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct WebAuthnAuthentication {
    pub person_id: String,
    pub security_version: u64,
    pub auth_time: u64,
}

#[async_trait]
pub trait IdentityApi: Send + Sync {
    async fn verify_password(
        &self,
        username: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult>;

    async fn verify_person_password(
        &self,
        person_id: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult>;

    async fn security_snapshot(&self, person_id: &str) -> anyhow::Result<PersonSecuritySnapshot>;

    async fn authorize_admin(
        &self,
        person_id: &str,
        role: AdminRole,
        scope_id: Option<&str>,
    ) -> anyhow::Result<bool>;

    async fn webauthn_options(
        &self,
        person_id: &str,
        issuer: &str,
    ) -> anyhow::Result<Option<Value>>;

    #[allow(clippy::too_many_arguments)]
    async fn webauthn_complete(
        &self,
        issuer: &str,
        challenge_id: &str,
        credential_id: &str,
        client_data_json: &str,
        authenticator_data: &str,
        signature: &str,
    ) -> anyhow::Result<Option<WebAuthnAuthentication>>;
}

#[async_trait]
pub trait SessionApi: Send + Sync {
    async fn validate_token(
        &self,
        issuer: &str,
        token: &str,
    ) -> anyhow::Result<Option<SessionContext>>;

    async fn get_session(&self, sid: &str) -> anyhow::Result<Option<SessionContext>>;

    async fn revoke_session(&self, issuer: &str, sid: &str) -> anyhow::Result<()>;

    async fn revoke_person(&self, person_id: &str) -> anyhow::Result<()>;
}

#[async_trait]
pub trait OidcRevoker: Send + Sync {
    async fn session_revocation_tasks(
        &self,
        issuer: &str,
        sid: &str,
        now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>>;

    async fn person_revocation_tasks(
        &self,
        person_id: &str,
        now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>>;
}
