use std::time::{SystemTime, UNIX_EPOCH};

use adscope_issuer::{CSRF_HEADER, SESSION_TOKEN_HEADER};
use adscope_protocol::{AdminRole, SessionContext};
use axum::http::HeaderMap;
use sha2::{Digest, Sha256};

use crate::{error::ApiError, state::AppState};

const SYNCER_KEY_HEADER: &str = "x-adscope-syncer-key";

pub(crate) async fn authorize_domain_syncer(
    repository: &adscope_store::Repository,
    domain_id: &str,
    syncer_key: Option<&str>,
) -> Result<adscope_store::DomainRecord, ApiError> {
    let domain = repository
        .get_domain(domain_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::Unauthorized)?;

    let Some(syncer_key) = syncer_key else {
        return Err(ApiError::Unauthorized);
    };

    let provided_hash = syncer_key_hash(syncer_key);
    if !constant_time_eq(domain.syncer_key_hash.as_bytes(), provided_hash.as_bytes()) {
        return Err(ApiError::Unauthorized);
    }

    if !domain.enabled {
        return Err(ApiError::Forbidden);
    }

    Ok(domain)
}

pub(crate) fn syncer_key_from_headers(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(SYNCER_KEY_HEADER)
        .and_then(|value| value.to_str().ok())
}

pub(crate) fn syncer_key_hash(syncer_key: &str) -> String {
    format!("sha256:{}", sha256_hex(syncer_key.as_bytes()))
}

pub(crate) fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let max_len = left.len().max(right.len());
    let mut diff = left.len() ^ right.len();

    for index in 0..max_len {
        let left_byte = left.get(index).copied().unwrap_or_default();
        let right_byte = right.get(index).copied().unwrap_or_default();
        diff |= usize::from(left_byte ^ right_byte);
    }

    diff == 0
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub(crate) fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

pub(crate) async fn authenticate_session(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<SessionContext, ApiError> {
    let issuer = state
        .issuers
        .request_issuer(headers)
        .ok_or(ApiError::Unauthorized)?
        .to_string();
    let session_token =
        single_header(headers, SESSION_TOKEN_HEADER).ok_or(ApiError::Unauthorized)?;
    let context = state
        .session_api
        .validate_token(&issuer, session_token)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::Unauthorized)?;
    if context.issuer != issuer {
        return Err(ApiError::Unauthorized);
    }
    Ok(context)
}

pub(crate) fn require_csrf(headers: &HeaderMap, context: &SessionContext) -> Result<(), ApiError> {
    let provided = single_header(headers, CSRF_HEADER).ok_or(ApiError::Forbidden)?;
    if constant_time_eq(provided.as_bytes(), context.csrf_token.as_bytes()) {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

pub(crate) async fn authorize_admin(
    headers: &HeaderMap,
    state: &AppState,
    roles: &[AdminRole],
    scope_id: Option<&str>,
) -> Result<SessionContext, ApiError> {
    let context = authenticate_session(headers, state).await?;
    let now = unix_seconds().map_err(|_| ApiError::Persistence)?;
    let fresh = context.acr == "webauthn"
        && context.auth_time <= now.saturating_add(30)
        && now.saturating_sub(context.auth_time) <= state.config.admin_reauth_window_seconds;
    if !fresh {
        return Err(ApiError::ReauthRequired);
    }
    for role in roles {
        if state
            .repository
            .has_role(&context.person_id, *role, scope_id)
            .await
            .map_err(|_| ApiError::Persistence)?
        {
            return Ok(context);
        }
    }
    Err(ApiError::Forbidden)
}

pub(crate) fn unix_seconds() -> anyhow::Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
