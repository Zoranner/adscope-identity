use super::shared::*;
use super::*;
use crate::oidc::keys;

pub(super) async fn list_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<KeyQuery>,
) -> Result<Response, OidcApiError> {
    let _ = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None, false).await?;
    if !state.config.issuers.contains(&query.issuer) {
        return Err(OidcApiError::InvalidRequest);
    }
    let keys = state
        .oidc_store
        .list_signing_keys(&query.issuer)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .into_iter()
        .map(KeyView::from)
        .collect::<Vec<_>>();
    Ok(no_store_json(json!({ "keys": keys })))
}

#[derive(Debug, Deserialize)]
pub(super) struct KeyQuery {
    issuer: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RotateKeyRequest {
    issuer: String,
}

pub(super) async fn rotate_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<RotateKeyRequest>,
) -> Result<Response, OidcApiError> {
    let (session, _) = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None, true).await?;
    if !state.config.issuers.contains(&request.issuer) {
        return Err(OidcApiError::InvalidRequest);
    }
    let mut key = keys::generate_key_record(
        &request.issuer,
        &state.config.root_key,
        &state.config.root_key_id,
        "pending",
        0,
    )
    .map_err(|_| OidcApiError::ServerError)?;
    let now = now_unix_seconds();
    key.created_at = now;
    let audit_event = admin_audit_event(&session, "key.created", "success", Some(&key.kid));
    state
        .oidc_store
        .insert_signing_key(&key, Some(&audit_event))
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok(no_store_json(json!({ "key": KeyView::from(key) })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KeyActionRequest {
    issuer: String,
    kid: String,
    action: String,
}

pub(super) async fn key_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<KeyActionRequest>,
) -> Result<Response, OidcApiError> {
    let (session, _) = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None, true).await?;
    if !state.config.issuers.contains(&request.issuer) {
        return Err(OidcApiError::InvalidRequest);
    }
    let now = now_unix_seconds();
    let action = format!("key.{}", request.action);
    let audit_event = admin_audit_event(&session, &action, "success", Some(&request.kid));
    let changed = match request.action.as_str() {
        "activate" => keys::activate_signing_key(
            &state.oidc_store,
            &request.issuer,
            &request.kid,
            now,
            state.config.public_metadata_cache_seconds,
            Some(&audit_event),
        )
        .await
        .map_err(|_| OidcApiError::ServerError)?,
        "retire" => keys::retire_signing_key(
            &state.oidc_store,
            &request.issuer,
            &request.kid,
            now,
            state.config.min_key_retire_wait_seconds(),
            Some(&audit_event),
        )
        .await
        .map_err(|_| OidcApiError::ServerError)?,
        "revoke" => keys::revoke_signing_key(
            &state.oidc_store,
            &state.config,
            &request.issuer,
            &request.kid,
            now,
            Some(&audit_event),
        )
        .await
        .map_err(|_| OidcApiError::ServerError)?,
        _ => return Err(OidcApiError::InvalidRequest),
    };
    if !changed {
        return Err(OidcApiError::Conflict);
    }
    Ok((no_store(), StatusCode::NO_CONTENT).into_response())
}

pub(super) async fn reencrypt_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, OidcApiError> {
    let (session, _) = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None, true).await?;
    let now = now_unix_seconds();
    let audit_event = admin_audit_event(&session, "key.root_reencrypted", "success", Some("all"));
    let reencrypted =
        keys::reencrypt_all_signing_keys(&state.oidc_store, &state.config, now, Some(&audit_event))
            .await
            .map_err(|_| OidcApiError::ServerError)?;
    Ok(no_store_json(json!({ "reencrypted": reencrypted })))
}
#[derive(Debug, Serialize)]
pub(super) struct KeyView {
    issuer: String,
    kid: String,
    state: String,
    public_jwk: RsaJwk,
    created_at: i64,
    activated_at: Option<i64>,
    retired_at: Option<i64>,
    revoked_at: Option<i64>,
}

impl From<SigningKeyRecord> for KeyView {
    fn from(key: SigningKeyRecord) -> Self {
        let public_jwk = serde_json::from_str(&key.public_jwk).unwrap_or_else(|_| RsaJwk {
            kty: "RSA".to_string(),
            key_use: "sig".to_string(),
            alg: "RS256".to_string(),
            kid: key.kid.clone(),
            n: String::new(),
            e: String::new(),
        });
        Self {
            issuer: key.issuer,
            kid: key.kid,
            state: key.state,
            public_jwk,
            created_at: key.created_at,
            activated_at: key.activated_at,
            retired_at: key.retired_at,
            revoked_at: key.revoked_at,
        }
    }
}
