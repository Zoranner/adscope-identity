use std::sync::{Arc, Mutex};

use adscope_core::{
    AppState, CoreConfig, IdentityApi, OidcRevoker, SessionApi, StoreSessionService,
    WebAuthnAuthentication, build_router,
};
use adscope_issuer::IssuerRegistry;
use adscope_protocol::{AdminRole, PasswordVerificationResult, PersonSecuritySnapshot};
use adscope_store::{
    Repository, oidc::BackchannelTaskRecord, oidc::OidcStore, session::SessionStore,
};
use async_trait::async_trait;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

pub const ISSUER_A: &str = "https://auth-a.example.com";
pub const ISSUER_B: &str = "https://auth-b.example.com";
pub const PORTAL_KEY_A: &str = "1111111111111111111111111111111111111111111111111111111111111111";
pub const PORTAL_KEY_B: &str = "2222222222222222222222222222222222222222222222222222222222222222";

pub struct CoreState {
    pub snapshot: PersonSecuritySnapshot,
    pub password_ok: bool,
    pub admin_allowed: bool,
}

#[derive(Clone)]
pub struct MockCore {
    pub inner: Arc<Mutex<CoreState>>,
}

#[async_trait]
impl IdentityApi for MockCore {
    async fn verify_password(
        &self,
        username: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        let state = self.inner.lock().unwrap();
        let allowed = state.password_ok
            && username == "alice"
            && password == "correct"
            && state.snapshot.exists
            && state.snapshot.active;
        Ok(PasswordVerificationResult {
            authenticated: allowed,
            snapshot: allowed.then(|| state.snapshot.clone()),
        })
    }

    async fn verify_person_password(
        &self,
        person_id: &str,
        password: &str,
    ) -> anyhow::Result<PasswordVerificationResult> {
        let state = self.inner.lock().unwrap();
        let allowed =
            password == "correct" && person_id == state.snapshot.person_id && state.snapshot.active;
        Ok(PasswordVerificationResult {
            authenticated: allowed,
            snapshot: allowed.then(|| state.snapshot.clone()),
        })
    }

    async fn security_snapshot(&self, person_id: &str) -> anyhow::Result<PersonSecuritySnapshot> {
        let mut snapshot = self.inner.lock().unwrap().snapshot.clone();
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
        Ok(self.inner.lock().unwrap().admin_allowed)
    }

    async fn webauthn_options(
        &self,
        _person_id: &str,
        _issuer: &str,
    ) -> anyhow::Result<Option<Value>> {
        Ok(Some(json!({
            "challenge_id": "challenge-1",
            "publicKey": {
                "challenge": "Y2hhbGxlbmdl",
                "rpId": "auth-a.example.com",
                "allowCredentials": [{ "type": "public-key", "id": "credential" }],
                "timeout": 300000,
                "userVerification": "required"
            }
        })))
    }

    async fn webauthn_complete(
        &self,
        _issuer: &str,
        _challenge_id: &str,
        _credential_id: &str,
        _client_data_json: &str,
        _authenticator_data: &str,
        _signature: &str,
    ) -> anyhow::Result<Option<WebAuthnAuthentication>> {
        let snapshot = self.inner.lock().unwrap().snapshot.clone();
        Ok(Some(WebAuthnAuthentication {
            person_id: snapshot.person_id,
            security_version: snapshot.security_version,
            auth_time: now_seconds() as u64,
        }))
    }
}

#[derive(Clone, Default)]
pub struct MockOidcRevoker {
    pub events: Arc<Mutex<Vec<Value>>>,
}

#[async_trait]
impl OidcRevoker for MockOidcRevoker {
    async fn session_revocation_tasks(
        &self,
        issuer: &str,
        sid: &str,
        _now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
        self.events
            .lock()
            .unwrap()
            .push(json!({ "issuer": issuer, "sid": sid }));
        Ok(Vec::new())
    }

    async fn person_revocation_tasks(
        &self,
        person_id: &str,
        _now: i64,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
        self.events
            .lock()
            .unwrap()
            .push(json!({ "person_id": person_id }));
        Ok(Vec::new())
    }
}

pub fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

pub fn config(database_url: String) -> CoreConfig {
    let issuers = IssuerRegistry::from_issuers(
        &[ISSUER_A, ISSUER_B],
        &[(ISSUER_A, PORTAL_KEY_A), (ISSUER_B, PORTAL_KEY_B)],
    )
    .unwrap();
    let mut config = CoreConfig::for_tests(database_url, issuers, [7_u8; 32]);
    config.idle_ttl_seconds = 3_600;
    config.absolute_ttl_seconds = 43_200;
    config.login_max_failures = 3;
    config.login_failure_window_seconds = 900;
    config.login_lock_seconds = 60;
    config.login_lock_max_seconds = 3_600;
    config.admin_reauth_window_seconds = 900;
    config
}

pub async fn build_test_state(
    database_url: &str,
    core: Arc<MockCore>,
    oidc: Arc<MockOidcRevoker>,
) -> AppState {
    let session_store = SessionStore::connect(database_url).await.unwrap();
    let oidc_store = OidcStore::connect("sqlite::memory:").await.unwrap();
    let repository = Repository::connect("sqlite::memory:").await.unwrap();
    repository.initialize_schema().await.unwrap();
    let config = config(database_url.to_string());
    let identity: Arc<dyn IdentityApi> = core;
    let revoker: Arc<dyn OidcRevoker> = oidc;
    let session_api: Arc<dyn SessionApi> = Arc::new(StoreSessionService::new(
        session_store.clone(),
        config.idle_ttl_seconds,
        identity.clone(),
        revoker.clone(),
    ));
    AppState::new_for_tests_with_services(
        repository,
        session_store,
        oidc_store,
        config,
        identity,
        session_api,
        revoker,
    )
    .await
    .unwrap()
}
pub async fn send(
    state: &AppState,
    method: &str,
    path: &str,
    mut headers: Vec<(&str, String)>,
    body: Option<Value>,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(path);
    for (name, value) in &headers {
        builder = builder.header(*name, value);
    }
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    if !payload.is_empty() {
        headers.push(("content-type", "application/json".to_string()));
        builder = builder.header("content-type", "application/json");
    }
    let response = build_router(state.clone())
        .oneshot(builder.body(Body::from(payload)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, headers, body)
}

pub fn portal_headers(
    key: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
) -> Vec<(&'static str, String)> {
    portal_headers_with_ip(key, "10.0.0.5", cookie, csrf)
}

pub fn portal_headers_with_ip(
    key: &str,
    ip: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("x-adscope-workload-key", key.to_string()),
        ("x-adscope-client-ip", ip.to_string()),
    ];
    if let Some(cookie) = cookie {
        headers.push(("cookie", format!("adscope_session={cookie}")));
    }
    if let Some(csrf) = csrf {
        headers.push(("x-adscope-csrf-token", csrf.to_string()));
    }
    headers
}

pub fn session_cookie(headers: &axum::http::HeaderMap) -> Option<(String, String)> {
    let set_cookie = headers
        .get(header::SET_COOKIE)
        .and_then(|value| value.to_str().ok())?;
    let token = set_cookie
        .split(';')
        .next()?
        .split_once('=')
        .map(|(_, value)| value.to_string())?;
    Some((token, set_cookie.to_string()))
}
