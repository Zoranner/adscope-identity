use std::time::Duration;

use adscope_issuer::{CLIENT_IP_HEADER, CSRF_HEADER, constant_time_eq};
use adscope_protocol::{AdminRole, SessionContext, UserLoginRequest};
use adscope_store::session::{NewAuditEvent, ReauthUpdate, SessionRecord};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use serde_json::json;

use super::{
    error::SessionApiError, now_unix_seconds, random_urlsafe, session_context, sha256_token,
};
use crate::state::AppState;

const SESSION_COOKIE: &str = "adscope_session";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/login", post(authentication::login))
        .route("/api/auth/logout", post(authentication::logout))
        .route("/api/auth/session", get(authentication::session_status))
        .route("/api/auth/unlock", post(authentication::unlock_login))
        .route("/api/auth/reauth/password", post(reauth::reauth_password))
        .route(
            "/api/auth/reauth/webauthn/options",
            post(reauth::reauth_webauthn_options),
        )
        .route(
            "/api/auth/reauth/webauthn/complete",
            post(reauth::reauth_webauthn_complete),
        )
}

mod authentication;
mod reauth;

async fn load_cookie_session(
    state: &AppState,
    headers: &HeaderMap,
    jar: &CookieJar,
) -> Result<Option<(SessionRecord, SessionContext)>, SessionApiError> {
    let issuer = request_issuer(headers, state)?;
    let Some(token) = read_session_token(jar) else {
        return Ok(None);
    };
    let record = state
        .session_store
        .find_by_token_hash(&sha256_token(&token))
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    validate_record(state, record, &issuer).await
}

async fn validate_record(
    state: &AppState,
    record: Option<SessionRecord>,
    issuer: &str,
) -> Result<Option<(SessionRecord, SessionContext)>, SessionApiError> {
    super::validate_record_with(
        &state.session_store,
        &state.identity_api,
        state.config.idle_ttl_seconds,
        &state.oidc_revoker,
        record,
        issuer,
    )
    .await
    .map_err(|_| SessionApiError::Persistence)
}

fn session_json(context: &SessionContext) -> serde_json::Value {
    json!({
        "authenticated": true,
        "person_id": context.person_id,
        "issuer": context.issuer,
        "csrf_token": context.csrf_token,
        "auth_time": context.auth_time,
        "acr": context.acr,
        "amr": context.amr,
    })
}

fn request_issuer(headers: &HeaderMap, state: &AppState) -> Result<String, SessionApiError> {
    state
        .config
        .issuers
        .request_issuer(headers)
        .map(str::to_string)
        .ok_or(SessionApiError::Unauthorized)
}

fn require_csrf(headers: &HeaderMap, context: &SessionContext) -> Result<(), SessionApiError> {
    let provided = single_header(headers, CSRF_HEADER).ok_or(SessionApiError::Forbidden)?;
    if constant_time_eq(provided.as_bytes(), context.csrf_token.as_bytes()) {
        Ok(())
    } else {
        Err(SessionApiError::Forbidden)
    }
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

fn client_ip(headers: &HeaderMap) -> String {
    single_header(headers, CLIENT_IP_HEADER)
        .unwrap_or("unknown")
        .chars()
        .take(64)
        .collect()
}

fn read_session_token(jar: &CookieJar) -> Option<String> {
    jar.get(SESSION_COOKIE)
        .map(|cookie| cookie.value().to_string())
}

fn session_cookie(token: &str, max_age_seconds: u64) -> Cookie<'static> {
    let max_age = Duration::from_secs(max_age_seconds)
        .try_into()
        .expect("cookie max-age fits in cookie duration");
    Cookie::build((SESSION_COOKIE, token.to_string()))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(max_age)
        .build()
}

fn clear_session_cookie() -> Cookie<'static> {
    let max_age = Duration::ZERO
        .try_into()
        .expect("zero duration fits in cookie duration");
    Cookie::build((SESSION_COOKIE, ""))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(max_age)
        .build()
}

fn no_store() -> [(header::HeaderName, &'static str); 1] {
    [(header::CACHE_CONTROL, "no-store")]
}
