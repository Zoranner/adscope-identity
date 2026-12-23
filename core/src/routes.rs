pub(crate) mod admin;

use adscope_protocol::{
    CredentialBatch, CredentialEntry, DomainDirectoryConfig, PasswordChangeRequest,
    PasswordChangeResponse, SyncChannel, SyncerConfirmRequest, SyncerConfirmResponse,
    SyncerSyncRequest, SyncerSyncResponse, User, UserStatus,
};
use adscope_store::{CredentialCiphertextBatch, UserContactPatch, UserCredentialInput};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::{delete, get, patch, post},
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        authenticate_session, authorize_domain_syncer, require_csrf, syncer_key_from_headers,
        unix_seconds,
    },
    error::ApiError,
    password::PasswordEncryption,
    state::AppState,
    webauthn::{
        CHALLENGE_TTL_SECONDS, RP_NAME, encode_base64url, random_challenge, rp_id,
        verify_registration,
    },
};

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .nest("/api", api_routes())
        .merge(crate::session::routes())
        .merge(crate::oidc::routes())
        .with_state(state)
}

fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/me", get(get_me))
        .route("/me/contact", patch(update_me_contact))
        .route("/me/password", post(change_me_password))
        .route("/me/webauthn/credentials", get(list_webauthn_credentials))
        .route(
            "/me/webauthn/register/options",
            post(webauthn_register_options),
        )
        .route(
            "/me/webauthn/register/complete",
            post(webauthn_register_complete),
        )
        .route(
            "/me/webauthn/credentials/{credential_id}",
            delete(delete_webauthn_credential),
        )
        .merge(admin::routes())
        .route("/syncer/sync", post(syncer_sync))
        .route("/syncer/confirm", post(syncer_confirm))
        .fallback(api_not_found)
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    match state.repository.ping().await {
        Ok(()) => (StatusCode::OK, Json(HealthResponse { status: "ok" })),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthResponse {
                status: "unavailable",
            }),
        ),
    }
}

async fn api_not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

mod profile;
mod syncer;
mod webauthn;

use profile::{change_me_password, get_me, update_me_contact};
use syncer::{syncer_confirm, syncer_sync};
use webauthn::{
    delete_webauthn_credential, list_webauthn_credentials, webauthn_register_complete,
    webauthn_register_options,
};

pub(super) fn valid_password(password: &str) -> bool {
    !password.is_empty() && password.len() <= 1024
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[derive(Debug, Serialize)]
struct UserProfileResponse {
    person_id: String,
    username: String,
    display_name: String,
    surname: String,
    given_name: String,
    email: Option<String>,
    mobile: Option<String>,
    telephone: Option<String>,
    organizational_unit_id: String,
    status: UserStatus,
    security_version: u64,
}

impl UserProfileResponse {
    fn from_user(user: User, security_version: u64) -> Self {
        Self {
            person_id: user.person_id,
            username: user.username,
            display_name: user.display_name,
            surname: user.surname,
            given_name: user.given_name,
            email: user.email,
            mobile: user.mobile,
            telephone: user.telephone,
            organizational_unit_id: user.organizational_unit_id,
            status: user.status,
            security_version,
        }
    }
}

#[derive(Debug, Deserialize)]
struct UserContactPatchRequest {
    email: Option<String>,
    mobile: Option<String>,
    telephone: Option<String>,
}

#[derive(Debug, Serialize)]
struct UserContactUpdateResponse {
    profile: UserProfileResponse,
    directory_revision: u64,
}
