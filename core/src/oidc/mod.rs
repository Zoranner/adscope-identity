pub(crate) mod admin;
pub(crate) mod clients;
pub(crate) mod crypto;
pub(crate) mod error;
pub(crate) mod keys;
pub(crate) mod protocol;
pub(crate) mod tokens;

pub(crate) use adscope_store::oidc as store;

use std::sync::Arc;

use adscope_store::oidc::{BackchannelTaskRecord, OidcStore};
use async_trait::async_trait;

use crate::{config::CoreConfig, services::OidcRevoker, state::AppState};

pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .merge(protocol::routes())
        .merge(admin::routes())
}

pub(crate) async fn initialize_keys(state: &AppState) -> anyhow::Result<()> {
    keys::ensure_initial_keys(&state.oidc_store, &state.config).await
}

pub(crate) async fn deliver_backchannel_once(state: &AppState) -> anyhow::Result<usize> {
    state.deliver_backchannel_once().await
}

pub(crate) struct OidcSessionRevoker {
    store: OidcStore,
    config: Arc<CoreConfig>,
}

impl OidcSessionRevoker {
    pub(crate) fn new(store: OidcStore, config: Arc<CoreConfig>) -> Self {
        Self { store, config }
    }
}

#[async_trait]
impl OidcRevoker for OidcSessionRevoker {
    async fn session_revocation_tasks(
        &self,
        issuer: &str,
        sid: &str,
        now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
        protocol::session_revocation_tasks(&self.store, &self.config, issuer, sid, now).await
    }

    async fn person_revocation_tasks(
        &self,
        person_id: &str,
        now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
        protocol::person_revocation_tasks(&self.store, &self.config, person_id, now).await
    }
}
