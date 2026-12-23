use super::*;

#[derive(Clone)]
pub(crate) struct CoreState {
    pub(crate) snapshot: Arc<Mutex<PersonSecuritySnapshot>>,
}

#[async_trait]
impl IdentityApi for CoreState {
    async fn verify_password(
        &self,
        _username: &str,
        _password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        anyhow::bail!("not used in OIDC contract tests")
    }

    async fn verify_person_password(
        &self,
        _person_id: &str,
        _password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        anyhow::bail!("not used in OIDC contract tests")
    }

    async fn security_snapshot(&self, person_id: &str) -> anyhow::Result<PersonSecuritySnapshot> {
        let mut snapshot = self.snapshot.lock().unwrap().clone();
        if snapshot.person_id != person_id {
            snapshot.exists = false;
            snapshot.active = false;
        }
        Ok(snapshot)
    }

    async fn authorize_admin(
        &self,
        _person_id: &str,
        _role: AdminRole,
        _scope_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        Ok(true)
    }

    async fn webauthn_options(
        &self,
        _person_id: &str,
        _issuer: &str,
    ) -> anyhow::Result<Option<Value>> {
        anyhow::bail!("not used in OIDC contract tests")
    }

    async fn webauthn_complete(
        &self,
        _issuer: &str,
        _challenge_id: &str,
        _credential_id: &str,
        _client_data_json: &str,
        _authenticator_data: &str,
        _signature: &str,
    ) -> anyhow::Result<Option<adscope_core::WebAuthnAuthentication>> {
        anyhow::bail!("not used in OIDC contract tests")
    }
}

pub(crate) struct UnavailableCore;

#[async_trait]
impl IdentityApi for UnavailableCore {
    async fn verify_password(
        &self,
        _username: &str,
        _password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        anyhow::bail!("core unavailable")
    }

    async fn verify_person_password(
        &self,
        _person_id: &str,
        _password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        anyhow::bail!("core unavailable")
    }

    async fn security_snapshot(&self, _person_id: &str) -> anyhow::Result<PersonSecuritySnapshot> {
        anyhow::bail!("core unavailable")
    }

    async fn authorize_admin(
        &self,
        _person_id: &str,
        _role: AdminRole,
        _scope_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        anyhow::bail!("core unavailable")
    }

    async fn webauthn_options(
        &self,
        _person_id: &str,
        _issuer: &str,
    ) -> anyhow::Result<Option<Value>> {
        anyhow::bail!("core unavailable")
    }

    async fn webauthn_complete(
        &self,
        _issuer: &str,
        _challenge_id: &str,
        _credential_id: &str,
        _client_data_json: &str,
        _authenticator_data: &str,
        _signature: &str,
    ) -> anyhow::Result<Option<adscope_core::WebAuthnAuthentication>> {
        anyhow::bail!("core unavailable")
    }
}

#[derive(Clone, Default)]
pub(crate) struct SessionState {
    pub(crate) by_token: Arc<Mutex<HashMap<String, SessionContext>>>,
    pub(crate) by_sid: Arc<Mutex<HashMap<String, SessionContext>>>,
}

impl SessionState {
    pub(crate) fn insert(&self, token: &str, context: SessionContext) {
        self.by_sid
            .lock()
            .unwrap()
            .insert(context.sid.clone(), context.clone());
        self.by_token
            .lock()
            .unwrap()
            .insert(token.to_string(), context);
    }

    pub(crate) fn revoke(&self, issuer: &str, sid: &str) {
        let mut by_sid = self.by_sid.lock().unwrap();
        if by_sid
            .get(sid)
            .is_some_and(|context| context.issuer == issuer)
        {
            by_sid.remove(sid);
        }
        let mut by_token = self.by_token.lock().unwrap();
        by_token.retain(|_, context| !(context.issuer == issuer && context.sid == sid));
    }

    pub(crate) fn revoke_person_sessions(&self, person_id: &str) {
        self.by_sid
            .lock()
            .unwrap()
            .retain(|_, context| context.person_id != person_id);
        self.by_token
            .lock()
            .unwrap()
            .retain(|_, context| context.person_id != person_id);
    }
}

#[async_trait]
impl SessionApi for SessionState {
    async fn validate_token(
        &self,
        issuer: &str,
        token: &str,
    ) -> anyhow::Result<Option<SessionContext>> {
        Ok(self
            .by_token
            .lock()
            .unwrap()
            .get(token)
            .filter(|context| context.issuer == issuer)
            .cloned())
    }

    async fn get_session(&self, sid: &str) -> anyhow::Result<Option<SessionContext>> {
        Ok(self.by_sid.lock().unwrap().get(sid).cloned())
    }

    async fn revoke_session(&self, issuer: &str, sid: &str) -> anyhow::Result<()> {
        self.revoke(issuer, sid);
        Ok(())
    }

    async fn revoke_person(&self, person_id: &str) -> anyhow::Result<()> {
        self.revoke_person_sessions(person_id);
        Ok(())
    }
}

struct NoopOidcRevoker;

#[async_trait]
impl OidcRevoker for NoopOidcRevoker {
    async fn session_revocation_tasks(
        &self,
        _issuer: &str,
        _sid: &str,
        _now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
        Ok(Vec::new())
    }

    async fn person_revocation_tasks(
        &self,
        _person_id: &str,
        _now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
        Ok(Vec::new())
    }
}

pub(crate) async fn build_state(
    store: OidcStore,
    config: CoreConfig,
    core: Arc<dyn IdentityApi>,
    session: Arc<dyn SessionApi>,
) -> AppState {
    let repository = Repository::connect("sqlite::memory:").await.unwrap();
    repository.initialize_schema().await.unwrap();
    let session_store = SessionStore::connect("sqlite::memory:").await.unwrap();
    session_store.initialize_schema().await.unwrap();
    let revoker: Arc<dyn OidcRevoker> = Arc::new(NoopOidcRevoker);
    AppState::new_for_tests_with_services(
        repository,
        session_store,
        store,
        config,
        core,
        session,
        revoker,
    )
    .await
    .unwrap()
}

pub(crate) async fn serve(app: Router) -> (String, oneshot::Sender<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
    });
    (format!("http://{address}"), shutdown_tx)
}
pub(crate) async fn start_rp(received: Arc<Mutex<Vec<String>>>) -> (String, oneshot::Sender<()>) {
    let app = Router::new()
        .route("/backchannel", post(receive_backchannel))
        .with_state(received);
    serve(app).await
}

pub(crate) async fn receive_backchannel(
    State(received): State<Arc<Mutex<Vec<String>>>>,
    body: axum::body::Bytes,
) -> StatusCode {
    for (key, value) in url::form_urlencoded::parse(&body) {
        if key == "logout_token" {
            received.lock().unwrap().push(value.into_owned());
        }
    }
    StatusCode::NO_CONTENT
}

pub(crate) fn root_id(key: &[u8; 32]) -> String {
    hex::encode(&Sha256::digest(key)[..8])
}

pub(crate) fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

pub(crate) fn test_config(database_url: String) -> CoreConfig {
    let issuers = IssuerRegistry::from_issuers(
        &[ISSUER_A, ISSUER_B],
        &[(ISSUER_A, PORTAL_KEY_A), (ISSUER_B, PORTAL_KEY_B)],
    )
    .unwrap();
    let mut config = CoreConfig::for_tests(database_url, issuers, [7_u8; 32]);
    config.authorization_code_ttl_seconds = 120;
    config.token_ttl_seconds = 300;
    config.refresh_idle_ttl_seconds = 3_600;
    config.refresh_absolute_ttl_seconds = 86_400;
    config.auth_request_ttl_seconds = 300;
    config.admin_reauth_window_seconds = 900;
    config.public_metadata_cache_seconds = 3;
    config.rate_limit_per_ip_per_minute = 1_000;
    config.rate_limit_per_client_per_minute = 1_000;
    config
}
