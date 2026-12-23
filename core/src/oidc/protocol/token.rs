use super::client_auth::authenticate_client;
use super::http_utils::*;
use super::*;

pub(super) async fn token(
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
        .enforce_ip_rate_limit(&issuer, "token", &headers, rate_now)
        .await?;
    if !has_form_content_type(&headers) || body.len() > OIDC_BODY_LIMIT_BYTES {
        return Err(OidcApiError::InvalidRequest);
    }
    let fields = parse_form(&body)?;
    let grant_type = fields
        .get("grant_type")
        .cloned()
        .ok_or(OidcApiError::InvalidRequest)?;
    let allowed = match grant_type.as_str() {
        "authorization_code" => [
            "grant_type",
            "client_id",
            "client_secret",
            "code",
            "redirect_uri",
            "code_verifier",
        ]
        .as_slice(),
        "refresh_token" => [
            "grant_type",
            "client_id",
            "client_secret",
            "refresh_token",
            "scope",
        ]
        .as_slice(),
        _ => return Err(OidcApiError::UnsupportedGrantType),
    };
    if fields.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(OidcApiError::InvalidRequest);
    }
    let client = authenticate_client(&state, &issuer, &headers, &fields).await?;
    state
        .enforce_client_rate_limit(&issuer, &client.client_id, "token", rate_now)
        .await?;
    let now = crate::oidc::crypto::now_unix_seconds();
    match grant_type.as_str() {
        "authorization_code" => {
            exchange_authorization_code(&state, &issuer, &client, &fields, now).await
        }
        "refresh_token" => exchange_refresh_token(&state, &issuer, &client, &fields, now).await,
        _ => Err(OidcApiError::UnsupportedGrantType),
    }
}

async fn exchange_authorization_code(
    state: &AppState,
    issuer: &str,
    client: &ClientRecord,
    fields: &HashMap<String, String>,
    now: i64,
) -> Result<Response, OidcApiError> {
    let code = fields.get("code").ok_or(OidcApiError::InvalidRequest)?;
    let redirect_uri = fields
        .get("redirect_uri")
        .ok_or(OidcApiError::InvalidRequest)?;
    let code_verifier = fields
        .get("code_verifier")
        .ok_or(OidcApiError::InvalidRequest)?;
    validate_code_verifier(code_verifier).map_err(|_| OidcApiError::InvalidGrant)?;
    let code_hash = sha256_token(code);
    let record = state
        .oidc_store
        .get_authorization_code(&code_hash)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|record| record.issuer == issuer && record.client_id == client.client_id)
        .ok_or(OidcApiError::InvalidGrant)?;
    if record.used_at.is_some() {
        let _ = state
            .oidc_store
            .revoke_grants_for_source_code(issuer, &code_hash, now)
            .await;
        audit(
            state,
            ProtocolAudit {
                issuer,
                actor_person_id: None,
                actor_client_id: Some(&client.client_id),
                action: "token.code_replayed",
                outcome: "failure",
                reason_code: Some("invalid_grant"),
                target: None,
            },
        )
        .await;
        return Err(OidcApiError::InvalidGrant);
    }
    if record.issuer != issuer
        || record.client_id != client.client_id
        || record.redirect_uri != *redirect_uri
        || record.expires_at < now
        || !constant_time_eq(
            pkce_s256(code_verifier).as_bytes(),
            record.code_challenge.as_bytes(),
        )
    {
        return Err(OidcApiError::InvalidGrant);
    }
    if record
        .scopes
        .iter()
        .any(|scope| !client.allowed_scopes.iter().any(|allowed| allowed == scope))
        || !client.redirect_uris.iter().any(|uri| uri == redirect_uri)
        || !client_allows_resource(client, issuer, &record.resource)
    {
        return Err(OidcApiError::InvalidGrant);
    }
    let session = state
        .session_get(&record.session_sid)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|session| {
            session.issuer == issuer
                && session.person_id == record.person_id
                && session.security_version == record.security_version
        })
        .ok_or(OidcApiError::InvalidGrant)?;
    let snapshot = state
        .core_snapshot(&record.person_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if !snapshot.exists || !snapshot.active || snapshot.security_version != record.security_version
    {
        return Err(OidcApiError::InvalidGrant);
    }
    let grant_id = format!("grant_{}", random_id());
    let grant = GrantRecord {
        grant_id: grant_id.clone(),
        issuer: issuer.to_string(),
        client_id: client.client_id.clone(),
        person_id: record.person_id.clone(),
        session_sid: record.session_sid.clone(),
        scopes: record.scopes.clone(),
        resource: record.resource.clone(),
        security_version: record.security_version,
        source_code_hash: Some(code_hash.clone()),
        auth_time: record.auth_time,
        acr: record.acr.clone(),
        amr: record.amr.clone(),
        nonce: record.nonce.clone(),
        created_at: now,
        revoked_at: None,
    };
    let id_token = tokens::issue_id_token(
        state,
        tokens::IdTokenInput {
            issuer,
            client_id: &client.client_id,
            snapshot: &snapshot,
            scopes: &record.scopes,
            allowed_groups: &client.allowed_groups,
            auth_time: record.auth_time.max(0) as u64,
            nonce: record.nonce.as_deref(),
            acr: &record.acr,
            amr: &record.amr,
            sid: &session.sid,
            now: now.max(0) as u64,
        },
    )
    .await
    .map_err(|_| OidcApiError::ServerError)?;
    let (access_token, access_record) =
        tokens::issue_access_token(state, &grant, &snapshot, now.max(0) as u64)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
    let mut response = json!({
        "access_token": access_token,
        "token_type": "Bearer",
        "expires_in": state.config.token_ttl_seconds,
        "id_token": id_token,
        "scope": record.scopes.join(" "),
    });
    let refresh =
        if client.allow_refresh && record.scopes.iter().any(|scope| scope == "offline_access") {
            let (token_hash, refresh_token) =
                tokens::new_refresh_token().map_err(|_| OidcApiError::ServerError)?;
            let refresh = RefreshTokenRecord {
                token_hash,
                grant_id: grant_id.clone(),
                issuer: issuer.to_string(),
                client_id: client.client_id.clone(),
                state: "current".to_string(),
                issued_at: now,
                idle_expires_at: now + state.config.refresh_idle_ttl_seconds as i64,
                absolute_expires_at: now + state.config.refresh_absolute_ttl_seconds as i64,
                used_at: None,
                replaced_by: None,
            };
            response["refresh_token"] = json!(refresh_token);
            Some(refresh)
        } else {
            None
        };
    let issued_audit = AuditEventInput {
        issuer: Some(issuer.to_string()),
        actor_person_id: Some(record.person_id.clone()),
        actor_client_id: Some(client.client_id.clone()),
        action: "token.issued".to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        correlation_id: None,
        target: Some(grant_id.clone()),
        metadata: None,
    };
    match state
        .oidc_store
        .complete_code_exchange(CodeExchangeCommand {
            code_hash: &code_hash,
            issuer,
            client_id: &client.client_id,
            now,
            grant: &grant,
            access: &access_record,
            refresh: refresh.as_ref(),
            audit: &issued_audit,
        })
        .await
        .map_err(|_| OidcApiError::ServerError)?
    {
        CodeExchangeOutcome::Completed => Ok(token_json(response)),
        CodeExchangeOutcome::Replayed => {
            let _ = state
                .oidc_store
                .revoke_grants_for_source_code(issuer, &code_hash, now)
                .await;
            audit(
                state,
                ProtocolAudit {
                    issuer,
                    actor_person_id: None,
                    actor_client_id: Some(&client.client_id),
                    action: "token.code_replayed",
                    outcome: "failure",
                    reason_code: Some("invalid_grant"),
                    target: None,
                },
            )
            .await;
            Err(OidcApiError::InvalidGrant)
        }
        CodeExchangeOutcome::Invalid => Err(OidcApiError::InvalidGrant),
    }
}

async fn exchange_refresh_token(
    state: &AppState,
    issuer: &str,
    client: &ClientRecord,
    fields: &HashMap<String, String>,
    now: i64,
) -> Result<Response, OidcApiError> {
    if !client.allow_refresh {
        return Err(OidcApiError::InvalidGrant);
    }
    let refresh_token = fields
        .get("refresh_token")
        .ok_or(OidcApiError::InvalidRequest)?;
    let token_hash = sha256_token(refresh_token);
    let token = state
        .oidc_store
        .find_refresh_token(&token_hash)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .ok_or(OidcApiError::InvalidGrant)?;
    if token.issuer != issuer || token.client_id != client.client_id {
        return Err(OidcApiError::InvalidGrant);
    }
    let grant = state
        .oidc_store
        .get_grant(&token.grant_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|grant| {
            grant.issuer == issuer
                && grant.client_id == client.client_id
                && grant.revoked_at.is_none()
        })
        .ok_or(OidcApiError::InvalidGrant)?;
    if !client_allows_resource(client, issuer, &grant.resource)
        || grant
            .scopes
            .iter()
            .any(|scope| !client.allowed_scopes.iter().any(|allowed| allowed == scope))
    {
        return Err(OidcApiError::InvalidGrant);
    }
    let session = state
        .session_get(&grant.session_sid)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|session| {
            session.issuer == issuer
                && session.person_id == grant.person_id
                && session.security_version == grant.security_version
        })
        .ok_or(OidcApiError::InvalidGrant)?;
    let snapshot = state
        .core_snapshot(&grant.person_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if !snapshot.exists || !snapshot.active || snapshot.security_version != grant.security_version {
        return Err(OidcApiError::InvalidGrant);
    }
    let scopes = match fields.get("scope") {
        Some(scope) => {
            let scopes = validate_scopes(scope).map_err(|_| OidcApiError::InvalidScope)?;
            if scopes
                .iter()
                .any(|scope| !grant.scopes.iter().any(|allowed| allowed == scope))
            {
                return Err(OidcApiError::InvalidScope);
            }
            scopes
        }
        None => grant.scopes.clone(),
    };
    let (new_hash, new_refresh_token) =
        tokens::new_refresh_token().map_err(|_| OidcApiError::ServerError)?;
    let idle_expires_at =
        (now + state.config.refresh_idle_ttl_seconds as i64).min(token.absolute_expires_at);
    let new_refresh = RefreshTokenRecord {
        token_hash: new_hash,
        grant_id: grant.grant_id.clone(),
        issuer: issuer.to_string(),
        client_id: client.client_id.clone(),
        state: "current".to_string(),
        issued_at: now,
        idle_expires_at,
        absolute_expires_at: token.absolute_expires_at,
        used_at: None,
        replaced_by: None,
    };
    let current_grant = GrantRecord {
        scopes: scopes.clone(),
        ..grant.clone()
    };
    let id_token = tokens::issue_id_token(
        state,
        tokens::IdTokenInput {
            issuer,
            client_id: &client.client_id,
            snapshot: &snapshot,
            scopes: &scopes,
            allowed_groups: &client.allowed_groups,
            auth_time: grant.auth_time.max(0) as u64,
            nonce: None,
            acr: &grant.acr,
            amr: &grant.amr,
            sid: &session.sid,
            now: now.max(0) as u64,
        },
    )
    .await
    .map_err(|_| OidcApiError::ServerError)?;
    let (access_token, access_record) =
        tokens::issue_access_token(state, &current_grant, &snapshot, now.max(0) as u64)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
    let refreshed_audit = AuditEventInput {
        issuer: Some(issuer.to_string()),
        actor_person_id: Some(grant.person_id.clone()),
        actor_client_id: Some(client.client_id.clone()),
        action: "token.refreshed".to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        correlation_id: None,
        target: Some(grant.grant_id.clone()),
        metadata: None,
    };
    let reuse_audit = AuditEventInput {
        issuer: Some(issuer.to_string()),
        actor_person_id: Some(grant.person_id.clone()),
        actor_client_id: Some(client.client_id.clone()),
        action: "refresh.reused".to_string(),
        outcome: "failure".to_string(),
        reason_code: Some("invalid_grant".to_string()),
        correlation_id: None,
        target: Some(grant.grant_id.clone()),
        metadata: None,
    };
    match state
        .oidc_store
        .complete_refresh_exchange(RefreshExchangeCommand {
            old_hash: &token_hash,
            issuer,
            client_id: &client.client_id,
            now,
            new_refresh: &new_refresh,
            access: &access_record,
            audit: &refreshed_audit,
            reuse_audit: &reuse_audit,
        })
        .await
        .map_err(|_| OidcApiError::ServerError)?
    {
        RefreshExchangeOutcome::Rotated => Ok(token_json(json!({
            "access_token": access_token,
            "token_type": "Bearer",
            "expires_in": state.config.token_ttl_seconds,
            "id_token": id_token,
            "scope": scopes.join(" "),
            "refresh_token": new_refresh_token,
        }))),
        RefreshExchangeOutcome::Reused | RefreshExchangeOutcome::Invalid => {
            Err(OidcApiError::InvalidGrant)
        }
    }
}
