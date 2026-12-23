use adscope_issuer::{CSRF_HEADER, SESSION_TOKEN_HEADER, constant_time_eq};
use adscope_protocol::{AdminRole, SessionContext};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::oidc::{
    crypto::{
        now_unix_seconds, random_id, random_urlsafe, sha256_token, validate_backchannel_uri,
        validate_client_name, validate_post_logout_redirect_uris, validate_redirect_uris,
        validate_scopes,
    },
    error::OidcApiError,
    keys::RsaJwk,
    store::{AuditEventInput, BackchannelTaskRecord, ClientRecord, SigningKeyRecord},
    tokens,
};
use crate::state::AppState;

const ALL_ADMIN_ROLES: &[AdminRole] = &[
    AdminRole::DirectoryAdmin,
    AdminRole::IdentityPlatformAdmin,
    AdminRole::ApplicationAdmin,
];
const IDENTITY_ADMIN_ROLES: &[AdminRole] = &[AdminRole::IdentityPlatformAdmin];
const CLIENT_ADMIN_ROLES: &[AdminRole] = &[
    AdminRole::IdentityPlatformAdmin,
    AdminRole::ApplicationAdmin,
];

mod applications;
mod audit;
mod clients;
mod keys;
mod shared;
mod views;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/oidc/issuers", get(applications::list_issuers))
        .route(
            "/api/admin/oidc/applications",
            get(applications::list_applications).post(applications::create_application),
        )
        .route(
            "/api/admin/oidc/clients",
            get(clients::list_clients).post(clients::create_client),
        )
        .route(
            "/api/admin/oidc/clients/{id}",
            patch(clients::update_client),
        )
        .route(
            "/api/admin/oidc/clients/{id}/rotate-secret",
            post(clients::rotate_secret),
        )
        .route(
            "/api/admin/oidc/clients/{id}/retire-next-secret",
            post(clients::retire_next_secret),
        )
        .route("/api/admin/oidc/keys", get(keys::list_keys))
        .route("/api/admin/oidc/keys/rotate", post(keys::rotate_key))
        .route("/api/admin/oidc/keys/action", post(keys::key_action))
        .route("/api/admin/oidc/keys/reencrypt", post(keys::reencrypt_keys))
        .route("/api/admin/oidc/audit", get(audit::list_audit))
}
