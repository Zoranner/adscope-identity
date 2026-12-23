use adscope_protocol::{AdminRole, PasswordVerificationResult, PersonSecuritySnapshot};

use crate::{services::WebAuthnAuthentication, state::AppState};

impl AppState {
    pub(crate) async fn core_verify_password(
        &self,
        username: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        self.identity_api.verify_password(username, password).await
    }

    pub(crate) async fn core_verify_person_password(
        &self,
        person_id: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        self.identity_api
            .verify_person_password(person_id, password)
            .await
    }

    pub(crate) async fn core_security_snapshot(
        &self,
        person_id: &str,
    ) -> anyhow::Result<PersonSecuritySnapshot> {
        self.identity_api.security_snapshot(person_id).await
    }

    pub(crate) async fn core_admin_authorize(
        &self,
        person_id: &str,
        role: AdminRole,
    ) -> anyhow::Result<bool> {
        self.identity_api
            .authorize_admin(person_id, role, None)
            .await
    }

    pub(crate) async fn core_webauthn_options(
        &self,
        person_id: &str,
        issuer: &str,
    ) -> anyhow::Result<Option<serde_json::Value>> {
        self.identity_api.webauthn_options(person_id, issuer).await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn core_webauthn_complete(
        &self,
        issuer: &str,
        challenge_id: &str,
        credential_id: &str,
        client_data_json: &str,
        authenticator_data: &str,
        signature: &str,
    ) -> anyhow::Result<Option<WebAuthnAuthentication>> {
        self.identity_api
            .webauthn_complete(
                issuer,
                challenge_id,
                credential_id,
                client_data_json,
                authenticator_data,
                signature,
            )
            .await
    }
}
