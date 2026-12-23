use std::sync::{Arc, Mutex};

use adscope_protocol::SessionContext;
use async_trait::async_trait;

use crate::services::SessionApi;

#[derive(Default)]
pub struct StaticSessionValidator {
    sessions: Mutex<Vec<(String, SessionContext)>>,
}

impl StaticSessionValidator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, session_token: &str, context: SessionContext) {
        let mut sessions = self.sessions.lock().expect("session map lock");
        sessions.retain(|(token, _)| token != session_token);
        sessions.push((session_token.to_string(), context));
    }

    pub fn remove(&self, session_token: &str) {
        let mut sessions = self.sessions.lock().expect("session map lock");
        sessions.retain(|(token, _)| token != session_token);
    }

    pub async fn validate(
        &self,
        issuer: &str,
        session_token: &str,
    ) -> anyhow::Result<Option<SessionContext>> {
        let sessions = self.sessions.lock().expect("session map lock");
        Ok(sessions
            .iter()
            .find(|(token, context)| token == session_token && context.issuer == issuer)
            .map(|(_, context)| context.clone()))
    }
}

#[async_trait]
impl SessionApi for StaticSessionValidator {
    async fn validate_token(
        &self,
        issuer: &str,
        token: &str,
    ) -> anyhow::Result<Option<SessionContext>> {
        self.validate(issuer, token).await
    }

    async fn get_session(&self, sid: &str) -> anyhow::Result<Option<SessionContext>> {
        let sessions = self.sessions.lock().expect("session map lock");
        Ok(sessions
            .iter()
            .find(|(_, context)| context.sid == sid)
            .map(|(_, context)| context.clone()))
    }

    async fn revoke_session(&self, issuer: &str, sid: &str) -> anyhow::Result<()> {
        let mut sessions = self.sessions.lock().expect("session map lock");
        sessions.retain(|(_, context)| !(context.issuer == issuer && context.sid == sid));
        Ok(())
    }

    async fn revoke_person(&self, person_id: &str) -> anyhow::Result<()> {
        let mut sessions = self.sessions.lock().expect("session map lock");
        sessions.retain(|(_, context)| context.person_id != person_id);
        Ok(())
    }
}

pub type SharedSessionValidator = Arc<dyn SessionApi>;
