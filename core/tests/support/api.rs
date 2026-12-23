use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use adscope_core::{AppState, StaticSessionValidator, build_router};
use adscope_issuer::{CSRF_HEADER, IssuerRegistry, SESSION_TOKEN_HEADER, WORKLOAD_KEY_HEADER};
use adscope_protocol::{AdminRole, OrganizationalUnit, SessionContext, UserStatus};
use adscope_store::{Repository, UserDirectoryPatch};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value as JsonValue, json};
use tower::ServiceExt;

pub const ISSUER_A: &str = "https://auth-a.example.com";
pub const PORTAL_KEY_A: &str = "1111111111111111111111111111111111111111111111111111111111111111";
pub const ENCRYPTION_KEY: &str = "test-password-encryption-key";

pub struct TestEnv {
    pub repository: Repository,
    pub validator: Arc<StaticSessionValidator>,
    pub state: AppState,
    pub app: Router,
}

pub fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

pub fn directory_patch(person_id: &str, username: &str, status: UserStatus) -> UserDirectoryPatch {
    UserDirectoryPatch {
        person_id: person_id.to_string(),
        username: username.to_string(),
        display_name: username.to_string(),
        surname: username.to_string(),
        given_name: String::new(),
        email: Some(format!("{username}@example.com")),
        mobile: None,
        telephone: None,
        organizational_unit_id: "ou-root".to_string(),
        status,
    }
}

pub fn session_context(
    person_id: &str,
    auth_time: u64,
    acr: &str,
    amr: &[&str],
    security_version: u64,
    csrf_token: &str,
) -> SessionContext {
    SessionContext {
        sid: format!("sid-{person_id}"),
        issuer: ISSUER_A.to_string(),
        person_id: person_id.to_string(),
        auth_time,
        acr: acr.to_string(),
        amr: amr.iter().map(|value| (*value).to_string()).collect(),
        security_version,
        csrf_token: csrf_token.to_string(),
    }
}

pub async fn test_env() -> TestEnv {
    let repository = Repository::connect("sqlite::memory:").await.unwrap();
    repository.initialize_schema().await.unwrap();
    repository
        .upsert_directory(
            vec![OrganizationalUnit {
                id: "ou-root".to_string(),
                name: "Root".to_string(),
                parent_id: None,
                changed_revision: 0,
            }],
            vec![directory_patch("admin-1", "admin", UserStatus::Active)],
            Vec::new(),
        )
        .await
        .unwrap();
    repository
        .assign_role("admin-1", AdminRole::IdentityPlatformAdmin, None, None)
        .await
        .unwrap();
    let validator = Arc::new(StaticSessionValidator::new());
    validator.insert(
        "admin-token",
        session_context(
            "admin-1",
            now_seconds(),
            "webauthn",
            &["webauthn"],
            repository.get_security_version("admin-1").await.unwrap(),
            "admin-csrf",
        ),
    );
    let registry = IssuerRegistry::from_issuers(&[ISSUER_A], &[(ISSUER_A, PORTAL_KEY_A)]).unwrap();
    let state = AppState::new_for_tests(
        repository.clone(),
        ENCRYPTION_KEY,
        registry,
        validator.clone(),
    )
    .await
    .unwrap();
    let app = build_router(state.clone());
    TestEnv {
        repository,
        validator,
        state,
        app,
    }
}

pub fn portal_request(
    method: Method,
    uri: &str,
    session_token: Option<&str>,
    csrf: Option<&str>,
    body: Option<JsonValue>,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(WORKLOAD_KEY_HEADER, PORTAL_KEY_A);
    if let Some(token) = session_token {
        builder = builder.header(SESSION_TOKEN_HEADER, token);
    }
    if let Some(csrf) = csrf {
        builder = builder.header(CSRF_HEADER, csrf);
    }
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    builder
        .body(
            body.map(|value| Body::from(value.to_string()))
                .unwrap_or_else(Body::empty),
        )
        .unwrap()
}

pub async fn json_body(response: axum::response::Response) -> JsonValue {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(JsonValue::Null)
}

pub async fn create_user(env: &TestEnv) -> String {
    let response = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            "/api/admin/users",
            Some("admin-token"),
            Some("admin-csrf"),
            Some(json!({
                "username": "alice",
                "display_name": "Alice",
                "surname": "Alice",
                "given_name": "",
                "email": "alice@example.com",
                "mobile": null,
                "telephone": null,
                "organizational_unit_id": "ou-root",
                "status": "active",
                "initial_password": "initial-password"
            })),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    body["user"]["person_id"].as_str().unwrap().to_string()
}
