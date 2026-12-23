use super::client_auth::*;
use super::grants::*;
use super::http_utils::*;
use super::*;

pub(super) async fn userinfo(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    state
        .enforce_ip_rate_limit(
            &issuer,
            "userinfo",
            &headers,
            crate::oidc::crypto::now_unix_seconds(),
        )
        .await?;
    let token = bearer_token(&headers).ok_or(OidcApiError::InvalidToken)?;
    let audience = userinfo_audience(&issuer);
    let claims =
        verify_jwt::<AccessTokenClaims>(&state.oidc_store, &issuer, token, Some(&audience), true)
            .await
            .map_err(|_| OidcApiError::InvalidToken)?;
    if claims.iss != issuer || claims.aud != audience {
        return Err(OidcApiError::InvalidToken);
    }
    state
        .enforce_client_rate_limit(
            &issuer,
            &claims.client_id,
            "userinfo",
            crate::oidc::crypto::now_unix_seconds(),
        )
        .await?;
    let client = state
        .oidc_store
        .get_client_by_issuer_id(&issuer, &claims.client_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|client| client.enabled)
        .ok_or(OidcApiError::InvalidToken)?;
    let access = state
        .oidc_store
        .get_access_token(&claims.jti)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|access| {
            access.revoked_at.is_none()
                && access.grant_id == claims.grant_id
                && access.issuer == issuer
                && access.client_id == claims.client_id
                && access.audience == audience
                && access.expires_at >= crate::oidc::crypto::now_unix_seconds()
        })
        .ok_or(OidcApiError::InvalidToken)?;
    let grant = state
        .oidc_store
        .get_grant(&access.grant_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|grant| grant.revoked_at.is_none() && grant.issuer == issuer)
        .ok_or(OidcApiError::InvalidToken)?;
    let session = state
        .session_get(&claims.sid)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|session| {
            session.issuer == issuer
                && session.person_id == grant.person_id
                && session.security_version == grant.security_version
        })
        .ok_or(OidcApiError::InvalidToken)?;
    let snapshot = state
        .core_snapshot(&grant.person_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if !snapshot.exists
        || !snapshot.active
        || snapshot.security_version != grant.security_version
        || session.person_id != snapshot.person_id
    {
        return Err(OidcApiError::InvalidToken);
    }
    let scopes = claims.scope.split(' ').collect::<Vec<_>>();
    let mut response = serde_json::Map::new();
    response.insert("sub".to_string(), json!(snapshot.person_id));
    if scopes.contains(&"profile") {
        if let Some(username) = snapshot.username {
            response.insert("preferred_username".to_string(), json!(username));
        }
        if let Some(name) = snapshot.display_name {
            response.insert("name".to_string(), json!(name));
        }
    }
    if scopes.contains(&"email")
        && let Some(email) = snapshot.email
    {
        response.insert("email".to_string(), json!(email));
    }
    if scopes.contains(&"groups") && !client.allowed_groups.is_empty() {
        let groups = snapshot
            .groups
            .iter()
            .filter(|group| {
                client
                    .allowed_groups
                    .iter()
                    .any(|allowed| allowed == *group)
            })
            .cloned()
            .collect::<Vec<_>>();
        response.insert("groups".to_string(), json!(groups));
    }
    Ok((no_store(), Json(serde_json::Value::Object(response))).into_response())
}

pub(super) async fn revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    body: Bytes,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    if uri.query().is_some() {
        return Err(OidcApiError::InvalidRequest);
    }
    let rate_now = crate::oidc::crypto::now_unix_seconds();
    state
        .enforce_ip_rate_limit(&issuer, "revoke", &headers, rate_now)
        .await?;
    if !has_form_content_type(&headers) || body.len() > OIDC_BODY_LIMIT_BYTES {
        return Err(OidcApiError::InvalidRequest);
    }
    let fields = parse_form(&body)?;
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "token" | "token_type_hint" | "client_id" | "client_secret"
        )
    }) {
        return Err(OidcApiError::InvalidRequest);
    }
    let token = fields.get("token").ok_or(OidcApiError::InvalidRequest)?;
    let client = authenticate_client(&state, &issuer, &headers, &fields).await?;
    state
        .enforce_client_rate_limit(&issuer, &client.client_id, "revoke", rate_now)
        .await?;
    let now = crate::oidc::crypto::now_unix_seconds();
    let token_hash = sha256_token(token);
    if let Some(refresh) = state
        .oidc_store
        .find_refresh_token(&token_hash)
        .await
        .map_err(|_| OidcApiError::ServerError)?
    {
        if refresh.issuer == issuer && refresh.client_id == client.client_id {
            let event = AuditEventInput {
                issuer: Some(issuer.clone()),
                actor_person_id: None,
                actor_client_id: Some(client.client_id.clone()),
                action: "token.revoked".to_string(),
                outcome: "success".to_string(),
                reason_code: None,
                correlation_id: None,
                target: Some(refresh.grant_id.clone()),
                metadata: None,
            };
            state
                .oidc_store
                .revoke_grant_with_audit(&refresh.grant_id, now, &event)
                .await
                .map_err(|_| OidcApiError::ServerError)?;
        }
        return Ok((no_store(), StatusCode::OK).into_response());
    }
    if let Ok(claims) =
        verify_jwt::<AccessTokenClaims>(&state.oidc_store, &issuer, token, None, false).await
        && claims.iss == issuer
        && claims.client_id == client.client_id
    {
        let event = AuditEventInput {
            issuer: Some(issuer.clone()),
            actor_person_id: None,
            actor_client_id: Some(client.client_id.clone()),
            action: "token.revoked".to_string(),
            outcome: "success".to_string(),
            reason_code: None,
            correlation_id: None,
            target: Some(claims.jti.clone()),
            metadata: None,
        };
        state
            .oidc_store
            .revoke_access_token_with_audit(&claims.jti, &client.client_id, now, &event)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
    }
    Ok((no_store(), StatusCode::OK).into_response())
}

pub(super) async fn introspect(
    State(state): State<AppState>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    body: Bytes,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    if uri.query().is_some() {
        return Err(OidcApiError::InvalidRequest);
    }
    let rate_now = crate::oidc::crypto::now_unix_seconds();
    state
        .enforce_ip_rate_limit(&issuer, "introspect", &headers, rate_now)
        .await?;
    if !has_form_content_type(&headers) || body.len() > OIDC_BODY_LIMIT_BYTES {
        return Err(OidcApiError::InvalidRequest);
    }
    let fields = parse_form(&body)?;
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "token" | "token_type_hint" | "client_id" | "client_secret"
        )
    }) {
        return Err(OidcApiError::InvalidRequest);
    }
    let token = fields.get("token").ok_or(OidcApiError::InvalidRequest)?;
    let client = authenticate_client(&state, &issuer, &headers, &fields).await?;
    state
        .enforce_client_rate_limit(&issuer, &client.client_id, "introspect", rate_now)
        .await?;
    if !client.is_confidential() || !client.can_introspect {
        return Err(OidcApiError::Unauthorized);
    }
    let now = crate::oidc::crypto::now_unix_seconds();
    if let Ok(claims) =
        verify_jwt::<AccessTokenClaims>(&state.oidc_store, &issuer, token, None, true).await
        && claims.iss == issuer
    {
        if !client_can_audience(&client, &claims.aud) {
            return Err(OidcApiError::Unauthorized);
        }
        let active = access_token_active(&state, &issuer, &claims, now).await;
        if active {
            return Ok(token_json(json!({
                "active": true,
                "scope": claims.scope,
                "client_id": claims.client_id,
                "token_type": "Bearer",
                "exp": claims.exp,
                "iat": claims.iat,
                "sub": claims.sub,
                "aud": claims.aud,
                "iss": claims.iss,
            })));
        }
        return Ok(token_json(json!({ "active": false })));
    }
    let token_hash = sha256_token(token);
    let Some(refresh) = state
        .oidc_store
        .find_refresh_token(&token_hash)
        .await
        .map_err(|_| OidcApiError::ServerError)?
    else {
        return Ok(token_json(json!({ "active": false })));
    };
    if refresh.issuer != issuer {
        return Ok(token_json(json!({ "active": false })));
    }
    let Some(grant) = state
        .oidc_store
        .get_grant(&refresh.grant_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|grant| grant.revoked_at.is_none() && grant.issuer == issuer)
    else {
        return Ok(token_json(json!({ "active": false })));
    };
    if !client_can_audience(&client, &grant.resource) {
        return Err(OidcApiError::Unauthorized);
    }
    if refresh.client_id != grant.client_id
        || refresh.state != "current"
        || now > refresh.idle_expires_at
        || now > refresh.absolute_expires_at
    {
        return Ok(token_json(json!({ "active": false })));
    }
    let active = grant_session_and_person_active(&state, &issuer, &grant).await;
    if !active {
        return Ok(token_json(json!({ "active": false })));
    }
    Ok(token_json(json!({
        "active": true,
        "scope": grant.scopes.join(" "),
        "client_id": grant.client_id,
        "token_type": "refresh_token",
        "exp": refresh.idle_expires_at,
        "iat": refresh.issued_at,
        "sub": grant.person_id,
        "aud": grant.resource,
        "iss": issuer,
    })))
}
