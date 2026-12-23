use adscope_protocol::{AdminRole, PersonSecuritySnapshot, SessionContext};

use crate::state::AppState;

impl AppState {
    pub(crate) async fn session_validate_token(
        &self,
        issuer: &str,
        token: &str,
    ) -> anyhow::Result<Option<SessionContext>> {
        self.session_api.validate_token(issuer, token).await
    }

    pub(crate) async fn session_get(&self, sid: &str) -> anyhow::Result<Option<SessionContext>> {
        self.session_api.get_session(sid).await
    }

    pub(crate) async fn session_revoke(&self, issuer: &str, sid: &str) -> anyhow::Result<()> {
        self.session_api.revoke_session(issuer, sid).await
    }

    pub(crate) async fn core_snapshot(
        &self,
        person_id: &str,
    ) -> anyhow::Result<PersonSecuritySnapshot> {
        self.identity_api.security_snapshot(person_id).await
    }

    pub(crate) async fn core_authorize(
        &self,
        person_id: &str,
        role: AdminRole,
        scope_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        self.identity_api
            .authorize_admin(person_id, role, scope_id)
            .await
    }
}
