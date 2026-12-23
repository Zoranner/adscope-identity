use super::grants::require_session;
use super::http_utils::*;
use super::*;

pub(super) async fn list_consents(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    let session = require_session(&state, &headers, &issuer).await?;
    let consents = state
        .oidc_store
        .list_consents(&issuer, &session.person_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    let mut items = Vec::with_capacity(consents.len());
    for consent in consents {
        let client_name = state
            .oidc_store
            .get_client_by_issuer_id(&issuer, &consent.client_id)
            .await
            .map_err(|_| OidcApiError::ServerError)?
            .map(|client| client.name);
        items.push(json!({
            "issuer": consent.issuer,
            "person_id": consent.person_id,
            "client_id": consent.client_id,
            "client_name": client_name,
            "scopes": consent.scopes,
            "granted_at": consent.granted_at,
        }));
    }
    Ok((no_store(), Json(json!({ "consents": items }))).into_response())
}

pub(super) async fn revoke_consent(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(client_id): axum::extract::Path<String>,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    let session = require_session(&state, &headers, &issuer).await?;
    let csrf = single_header(&headers, CSRF_HEADER).ok_or(OidcApiError::Forbidden)?;
    if !constant_time_eq(csrf.as_bytes(), session.csrf_token.as_bytes()) {
        return Err(OidcApiError::Forbidden);
    }
    let now = crate::oidc::crypto::now_unix_seconds();
    let event = AuditEventInput {
        issuer: Some(issuer.clone()),
        actor_person_id: Some(session.person_id.clone()),
        actor_client_id: None,
        action: "consent.revoked".to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        correlation_id: None,
        target: Some(client_id.clone()),
        metadata: None,
    };
    state
        .oidc_store
        .revoke_consent_and_grants(&issuer, &session.person_id, &client_id, now, &event)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok((no_store(), StatusCode::NO_CONTENT).into_response())
}
pub(super) async fn discovery(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    let metadata = json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth2/authorize"),
        "token_endpoint": format!("{issuer}/oauth2/token"),
        "userinfo_endpoint": format!("{issuer}/oauth2/userinfo"),
        "jwks_uri": format!("{issuer}/.well-known/jwks.json"),
        "revocation_endpoint": format!("{issuer}/oauth2/revoke"),
        "introspection_endpoint": format!("{issuer}/oauth2/introspect"),
        "end_session_endpoint": format!("{issuer}/oauth2/logout"),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "scopes_supported": ["openid", "profile", "email", "groups", "offline_access"],
        "token_endpoint_auth_methods_supported": [
            "client_secret_basic",
            "client_secret_post",
            "none"
        ],
        "code_challenge_methods_supported": ["S256"],
        "backchannel_logout_supported": true,
        "backchannel_logout_session_supported": true
    });
    let mut response = (StatusCode::OK, Json(metadata)).into_response();
    let cache = if state.config.public_metadata_cache_seconds > 0 {
        format!(
            "public, max-age={}",
            state.config.public_metadata_cache_seconds
        )
    } else {
        "no-store".to_string()
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_str(&cache).unwrap(),
    );
    Ok(response)
}

pub(super) async fn jwks(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    let jwks = jwks_for_issuer(&state.oidc_store, &issuer)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    let mut response = Json(jwks).into_response();
    let cache = format!(
        "public, max-age={}",
        state.config.public_metadata_cache_seconds
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_str(&cache).unwrap(),
    );
    Ok(response)
}
