use super::*;

pub(super) async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(request): Json<UserLoginRequest>,
) -> Result<Response, SessionApiError> {
    let issuer = request_issuer(&headers, &state)?;
    let username = request.username.trim();
    if username.is_empty()
        || username.chars().count() > 256
        || request.password.is_empty()
        || request.password.len() > 1024
    {
        return Err(SessionApiError::BadRequest);
    }
    let now = now_unix_seconds();
    let ip = client_ip(&headers);
    let account_key = format!("account:{issuer}:{}", username.to_ascii_lowercase());
    let ip_key = format!("ip:{issuer}:{ip}");
    let keys = [account_key.clone(), ip_key.clone()];
    if state
        .session_store
        .login_limit_locked(&keys, now)
        .await
        .map_err(|_| SessionApiError::Persistence)?
    {
        return Err(SessionApiError::TooManyRequests);
    }

    let verification = state
        .core_verify_password(username, &request.password)
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    let snapshot = verification
        .snapshot
        .filter(|snapshot| verification.authenticated && snapshot.exists && snapshot.active);
    let Some(snapshot) = snapshot else {
        state
            .session_store
            .record_login_failure(
                &keys,
                now,
                state.config.login_failure_window_seconds,
                state.config.login_max_failures,
                state.config.login_lock_seconds,
                state.config.login_lock_max_seconds,
            )
            .await
            .map_err(|_| SessionApiError::Persistence)?;
        let _ = state
            .session_store
            .append_audit_event(&NewAuditEvent {
                occurred_at: now,
                issuer: Some(issuer.clone()),
                actor_person_id: None,
                action: "login.failed".to_string(),
                outcome: "failure".to_string(),
                reason_code: Some("invalid_credentials".to_string()),
                target: Some(username.to_string()),
            })
            .await;
        return Err(SessionApiError::Unauthorized);
    };

    state
        .session_store
        .clear_login_limits(&keys)
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    let token = random_urlsafe(32).map_err(|_| SessionApiError::Persistence)?;
    let sid = random_urlsafe(18).map_err(|_| SessionApiError::Persistence)?;
    let csrf_token = random_urlsafe(32).map_err(|_| SessionApiError::Persistence)?;
    let absolute_expires_at = now + state.config.absolute_ttl_seconds as i64;
    let record = SessionRecord {
        sid: sid.clone(),
        token_hash: sha256_token(&token),
        issuer: issuer.clone(),
        person_id: snapshot.person_id.clone(),
        auth_time: now,
        last_seen_at: now,
        idle_expires_at: now + state.config.idle_ttl_seconds as i64,
        absolute_expires_at,
        security_version: snapshot.security_version,
        acr: "pwd".to_string(),
        amr: vec!["pwd".to_string()],
        csrf_token: csrf_token.clone(),
        revoked_at: None,
    };
    state
        .session_store
        .create_session_with_audit(
            &record,
            &NewAuditEvent {
                occurred_at: now,
                issuer: Some(issuer.clone()),
                actor_person_id: Some(snapshot.person_id.clone()),
                action: "login.succeeded".to_string(),
                outcome: "success".to_string(),
                reason_code: None,
                target: Some(snapshot.person_id.clone()),
            },
        )
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    let context = session_context(&record);
    let cookie = session_cookie(&token, state.config.absolute_ttl_seconds);
    Ok((no_store(), jar.add(cookie), Json(session_json(&context))).into_response())
}

pub(super) async fn session_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<Response, SessionApiError> {
    match load_cookie_session(&state, &headers, &jar).await? {
        Some((_, context)) => Ok((no_store(), Json(session_json(&context))).into_response()),
        None => Ok((
            no_store(),
            jar.add(clear_session_cookie()),
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "authenticated": false })),
            ),
        )
            .into_response()),
    }
}

pub(super) async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<Response, SessionApiError> {
    let issuer = request_issuer(&headers, &state)?;
    let now = now_unix_seconds();
    if let Some(token) = read_session_token(&jar) {
        let token_hash = sha256_token(&token);
        let record = state
            .session_store
            .find_by_token_hash(&token_hash)
            .await
            .map_err(|_| SessionApiError::Persistence)?;
        if let Some(record) =
            record.filter(|record| record.issuer == issuer && record.revoked_at.is_none())
        {
            let context = session_context(&record);
            require_csrf(&headers, &context)?;
            let tasks = state
                .oidc_revoker
                .session_revocation_tasks(&issuer, &record.sid, now)
                .await
                .unwrap_or_default();
            let _ = state
                .session_store
                .revoke_session_with_oidc(
                    &issuer,
                    &record.sid,
                    now,
                    Some(&NewAuditEvent {
                        occurred_at: now,
                        issuer: Some(issuer.clone()),
                        actor_person_id: Some(record.person_id.clone()),
                        action: "logout".to_string(),
                        outcome: "success".to_string(),
                        reason_code: None,
                        target: Some(record.sid.clone()),
                    }),
                    &tasks,
                )
                .await
                .map_err(|_| SessionApiError::Persistence)?;
        }
    }
    Ok((
        no_store(),
        jar.add(clear_session_cookie()),
        StatusCode::NO_CONTENT,
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UnlockLoginRequest {
    username: String,
    #[serde(default)]
    ip: Option<String>,
}

pub(super) async fn unlock_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(request): Json<UnlockLoginRequest>,
) -> Result<Response, SessionApiError> {
    let Some((record, context)) = load_cookie_session(&state, &headers, &jar).await? else {
        return Err(SessionApiError::Unauthorized);
    };
    require_csrf(&headers, &context)?;
    let now = now_unix_seconds();
    let admin_now = now.max(0) as u64;
    let fresh = context.acr == "webauthn"
        && context.auth_time <= admin_now.saturating_add(30)
        && admin_now.saturating_sub(context.auth_time) <= state.config.admin_reauth_window_seconds;
    if !fresh {
        return Err(SessionApiError::Forbidden);
    }
    let username = request.username.trim();
    if username.is_empty() || username.chars().count() > 256 {
        return Err(SessionApiError::BadRequest);
    }
    let mut allowed = state
        .core_admin_authorize(&record.person_id, AdminRole::DirectoryAdmin)
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    if !allowed {
        allowed = state
            .core_admin_authorize(&record.person_id, AdminRole::IdentityPlatformAdmin)
            .await
            .map_err(|_| SessionApiError::Persistence)?;
    }
    if !allowed {
        return Err(SessionApiError::Forbidden);
    }
    let mut keys = vec![format!(
        "account:{}:{}",
        record.issuer,
        username.to_ascii_lowercase()
    )];
    if let Some(ip) = request
        .ip
        .as_deref()
        .map(str::trim)
        .filter(|ip| !ip.is_empty())
    {
        if ip.chars().count() > 64 {
            return Err(SessionApiError::BadRequest);
        }
        keys.push(format!("ip:{}:{}", record.issuer, ip));
    }
    state
        .session_store
        .clear_login_limits(&keys)
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    state
        .session_store
        .append_audit_event(&NewAuditEvent {
            occurred_at: now,
            issuer: Some(record.issuer.clone()),
            actor_person_id: Some(record.person_id.clone()),
            action: "login.unlocked".to_string(),
            outcome: "success".to_string(),
            reason_code: None,
            target: Some(username.to_string()),
        })
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    Ok((no_store(), StatusCode::NO_CONTENT).into_response())
}
