use std::collections::HashMap;

use adscope_issuer::{CLIENT_IP_HEADER, CSRF_HEADER, SESSION_TOKEN_HEADER, constant_time_eq};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{OriginalUri, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{delete, get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::oidc::{
    crypto::{
        pkce_s256, random_id, random_urlsafe, sha256_token, userinfo_audience, validate_client_id,
        validate_code_challenge, validate_code_verifier, validate_nonce, validate_redirect_match,
        validate_scopes, validate_state,
    },
    error::OidcApiError,
    keys::{jwks_for_issuer, verify_jwt},
    store::{
        AuditEventInput, AuthRequestRecord, AuthorizationCodeRecord, BackchannelTaskRecord,
        ClientRecord, CodeExchangeCommand, CodeExchangeOutcome, ConsentRecord, GrantRecord,
        RefreshExchangeCommand, RefreshExchangeOutcome, RefreshTokenRecord, client_allows_resource,
    },
    tokens::{self, AccessTokenClaims, IdTokenClaims},
};
use crate::state::AppState;

const OIDC_BODY_LIMIT_BYTES: usize = 16 * 1024;

mod authorize;
mod backchannel;
mod client_auth;
mod consent;
mod discovery;
mod grants;
mod http_utils;
mod logout;
mod rate_limits;
mod resources;
#[cfg(test)]
mod tests;
mod token;

pub(crate) use backchannel::{
    notify_session_revoked, person_revocation_tasks, session_revocation_tasks,
};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/.well-known/openid-configuration",
            get(discovery::discovery),
        )
        .route("/.well-known/jwks.json", get(discovery::jwks))
        .route(
            "/oauth2/authorize",
            get(authorize::authorize).post(consent::confirm_authorization),
        )
        .route(
            "/api/oauth2/authorize/context",
            get(authorize::authorize_context),
        )
        .route("/api/oauth2/consents", get(discovery::list_consents))
        .route(
            "/api/oauth2/consents/{client_id}",
            delete(discovery::revoke_consent),
        )
        .route("/oauth2/token", post(token::token))
        .route(
            "/oauth2/userinfo",
            get(resources::userinfo).post(resources::userinfo),
        )
        .route("/oauth2/revoke", post(resources::revoke))
        .route("/oauth2/introspect", post(resources::introspect))
        .route(
            "/oauth2/logout",
            get(logout::logout_get).post(logout::logout_post),
        )
}
