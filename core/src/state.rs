use std::{sync::Arc, time::Duration};

use adscope_issuer::IssuerRegistry;
use adscope_store::{Repository, oidc::OidcStore, session::SessionStore};

use crate::{
    config::CoreConfig,
    identity::IdentityService,
    oidc::OidcSessionRevoker,
    password::{
        BuiltInPasswordEncryption, DeterministicPasswordHash, PasswordEncryption,
        PasswordHashProvider, password_encryption_from_env, password_hash_from_env,
    },
    services::{IdentityApi, OidcRevoker, SessionApi},
    session::StoreSessionService,
};

const DEFAULT_BATCH_LIMIT: usize = 100;

#[derive(Clone)]
pub struct AppState {
    pub(crate) repository: Repository,
    pub(crate) session_store: SessionStore,
    pub(crate) oidc_store: OidcStore,
    pub(crate) batch_limit: usize,
    pub(crate) password_encryption: Arc<dyn PasswordEncryption>,
    pub(crate) password_hash: Arc<dyn PasswordHashProvider>,
    pub(crate) issuers: Arc<IssuerRegistry>,
    pub(crate) config: Arc<CoreConfig>,
    pub(crate) http: reqwest::Client,
    pub(crate) identity_api: Arc<dyn IdentityApi>,
    pub(crate) session_api: Arc<dyn SessionApi>,
    pub(crate) oidc_revoker: Arc<dyn OidcRevoker>,
}

impl AppState {
    pub fn from_config(
        repository: Repository,
        session_store: SessionStore,
        oidc_store: OidcStore,
        config: &CoreConfig,
    ) -> anyhow::Result<Self> {
        let password_encryption = password_encryption_from_env()?;
        let password_hash = password_hash_from_env()?;
        let issuers = Arc::new(config.issuers.clone());
        let identity_api: Arc<dyn IdentityApi> = Arc::new(IdentityService::new(
            repository.clone(),
            password_hash.clone(),
            issuers.clone(),
        ));
        let oidc_revoker: Arc<dyn OidcRevoker> = Arc::new(OidcSessionRevoker::new(
            oidc_store.clone(),
            Arc::new(config.clone()),
        ));
        let session_api: Arc<dyn SessionApi> = Arc::new(StoreSessionService::new(
            session_store.clone(),
            config.idle_ttl_seconds,
            identity_api.clone(),
            oidc_revoker.clone(),
        ));
        Ok(Self {
            repository,
            session_store,
            oidc_store,
            batch_limit: DEFAULT_BATCH_LIMIT,
            password_encryption,
            password_hash,
            issuers,
            config: Arc::new(config.clone()),
            http: http_client()?,
            identity_api,
            session_api,
            oidc_revoker,
        })
    }

    #[doc(hidden)]
    pub async fn new_for_tests(
        repository: Repository,
        password_encryption_key: impl Into<String>,
        issuers: IssuerRegistry,
        session_api: Arc<dyn SessionApi>,
    ) -> anyhow::Result<Self> {
        let session_store = SessionStore::connect("sqlite::memory:").await?;
        let oidc_store = OidcStore::connect("sqlite::memory:").await?;
        let config = CoreConfig::for_tests("sqlite::memory:".to_string(), issuers, [7_u8; 32]);
        let password_hash: Arc<dyn PasswordHashProvider> = Arc::new(DeterministicPasswordHash);
        let issuers = Arc::new(config.issuers.clone());
        let identity_api: Arc<dyn IdentityApi> = Arc::new(IdentityService::new(
            repository.clone(),
            password_hash.clone(),
            issuers.clone(),
        ));
        let oidc_revoker: Arc<dyn OidcRevoker> = Arc::new(OidcSessionRevoker::new(
            oidc_store.clone(),
            Arc::new(config.clone()),
        ));
        Ok(Self {
            repository,
            session_store,
            oidc_store,
            batch_limit: DEFAULT_BATCH_LIMIT,
            password_encryption: Arc::new(BuiltInPasswordEncryption::new(password_encryption_key)),
            password_hash,
            issuers,
            config: Arc::new(config),
            http: http_client()?,
            identity_api,
            session_api,
            oidc_revoker,
        })
    }

    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub async fn new_for_tests_with_services(
        repository: Repository,
        session_store: SessionStore,
        oidc_store: OidcStore,
        config: CoreConfig,
        identity_api: Arc<dyn IdentityApi>,
        session_api: Arc<dyn SessionApi>,
        oidc_revoker: Arc<dyn OidcRevoker>,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            repository,
            session_store,
            oidc_store,
            batch_limit: DEFAULT_BATCH_LIMIT,
            password_encryption: Arc::new(BuiltInPasswordEncryption::new(
                "test-password-encryption-key-00000000000000000000000000000000",
            )),
            password_hash: Arc::new(DeterministicPasswordHash),
            issuers: Arc::new(config.issuers.clone()),
            config: Arc::new(config),
            http: http_client()?,
            identity_api,
            session_api,
            oidc_revoker,
        })
    }

    pub async fn initialize_keys(&self) -> anyhow::Result<()> {
        crate::oidc::initialize_keys(self).await
    }

    #[doc(hidden)]
    pub fn identity_api(&self) -> Arc<dyn IdentityApi> {
        self.identity_api.clone()
    }

    #[doc(hidden)]
    pub fn session_api(&self) -> Arc<dyn SessionApi> {
        self.session_api.clone()
    }

    pub async fn maintenance_once(&self) -> anyhow::Result<()> {
        let _ = crate::oidc::deliver_backchannel_once(self).await?;
        self.oidc_store
            .purge_expired(crate::oidc::crypto::now_unix_seconds())
            .await?;
        self.session_store
            .purge_expired(crate::session::now_unix_seconds())
            .await?;
        Ok(())
    }

    pub fn with_batch_limit(mut self, batch_limit: usize) -> Self {
        self.batch_limit = batch_limit.max(1);
        self
    }
}

fn http_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(10))
        .build()?)
}
