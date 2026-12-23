use super::*;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PasswordReauthRequest {
    password: String,
}

pub(super) async fn reauth_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(request): Json<PasswordReauthRequest>,
) -> Result<Response, SessionApiError> {
    let Some((record, context)) = load_cookie_session(&state, &headers, &jar).await? else {
        return Err(SessionApiError::Unauthorized);
    };
    require_csrf(&headers, &context)?;
    if request.password.is_empty() || request.password.len() > 1024 {
        return Err(SessionApiError::BadRequest);
    }
    let now = now_unix_seconds();
    let current = state
        .core_security_snapshot(&record.person_id)
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    if !current.exists || !current.active || current.security_version != record.security_version {
        return Err(SessionApiError::Unauthorized);
    }
    let username = current.username.unwrap_or_default();
    if username.is_empty() {
        return Err(SessionApiError::Unauthorized);
    }
    let keys = [
        format!(
            "account:{}:{}",
            record.issuer,
            username.to_ascii_lowercase()
        ),
        format!("ip:{}:{}", record.issuer, client_ip(&headers)),
    ];
    if state
        .session_store
        .login_limit_locked(&keys, now)
        .await
        .map_err(|_| SessionApiError::Persistence)?
    {
        return Err(SessionApiError::TooManyRequests);
    }
    let verification = state
        .core_verify_person_password(&record.person_id, &request.password)
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    let Some(snapshot) = verification
        .snapshot
        .filter(|snapshot| verification.authenticated && snapshot.exists && snapshot.active)
    else {
        state
            .session_store
            .record_login_failure(
                &keys,
                now_unix_seconds(),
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
                occurred_at: now_unix_seconds(),
                issuer: Some(record.issuer.clone()),
                actor_person_id: Some(record.person_id.clone()),
                action: "reauth.failed".to_string(),
                outcome: "failure".to_string(),
                reason_code: Some("invalid_credentials".to_string()),
                target: Some(record.sid.clone()),
            })
            .await;
        return Err(SessionApiError::Unauthorized);
    };
    state
        .session_store
        .clear_login_limits(&keys)
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    if snapshot.security_version != record.security_version {
        return Err(SessionApiError::Unauthorized);
    }
    let now = now_unix_seconds();
    let csrf_token = random_urlsafe(32).map_err(|_| SessionApiError::Persistence)?;
    let audit = NewAuditEvent {
        occurred_at: now,
        issuer: Some(record.issuer.clone()),
        actor_person_id: Some(record.person_id.clone()),
        action: "session.reauthenticated".to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        target: Some(record.sid.clone()),
    };
    let amr = ["pwd".to_string()];
    let updated_session = state
        .session_store
        .update_reauth(&ReauthUpdate {
            sid: &record.sid,
            expected_security_version: record.security_version,
            auth_time: now,
            acr: "pwd",
            amr: &amr,
            security_version: snapshot.security_version,
            csrf_token: &csrf_token,
            audit: &audit,
        })
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    if !updated_session {
        return Err(SessionApiError::Unauthorized);
    }
    let mut updated = record.clone();
    updated.auth_time = now;
    updated.acr = "pwd".to_string();
    updated.amr = vec!["pwd".to_string()];
    updated.security_version = snapshot.security_version;
    updated.csrf_token = csrf_token;
    let context = session_context(&updated);
    Ok((no_store(), Json(session_json(&context))).into_response())
}

pub(super) async fn reauth_webauthn_options(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<Response, SessionApiError> {
    let Some((record, context)) = load_cookie_session(&state, &headers, &jar).await? else {
        return Err(SessionApiError::Unauthorized);
    };
    require_csrf(&headers, &context)?;
    let options = state
        .core_webauthn_options(&record.person_id, &record.issuer)
        .await
        .map_err(|_| SessionApiError::Persistence)?
        .ok_or(SessionApiError::Conflict)?;
    Ok((no_store(), Json(options)).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WebAuthnReauthCompleteRequest {
    challenge_id: String,
    credential_id: String,
    client_data_json: String,
    authenticator_data: String,
    signature: String,
}

pub(super) async fn reauth_webauthn_complete(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(request): Json<WebAuthnReauthCompleteRequest>,
) -> Result<Response, SessionApiError> {
    let Some((record, context)) = load_cookie_session(&state, &headers, &jar).await? else {
        return Err(SessionApiError::Unauthorized);
    };
    require_csrf(&headers, &context)?;
    let result = state
        .core_webauthn_complete(
            &record.issuer,
            &request.challenge_id,
            &request.credential_id,
            &request.client_data_json,
            &request.authenticator_data,
            &request.signature,
        )
        .await
        .map_err(|_| SessionApiError::Persistence)?
        .ok_or(SessionApiError::Unauthorized)?;
    if result.person_id != record.person_id {
        return Err(SessionApiError::Unauthorized);
    }
    if result.security_version != record.security_version {
        return Err(SessionApiError::Unauthorized);
    }
    let now = now_unix_seconds();
    let auth_time = i64::try_from(result.auth_time).map_err(|_| SessionApiError::Unauthorized)?;
    let csrf_token = random_urlsafe(32).map_err(|_| SessionApiError::Persistence)?;
    let audit = NewAuditEvent {
        occurred_at: now,
        issuer: Some(record.issuer.clone()),
        actor_person_id: Some(record.person_id.clone()),
        action: "session.webauthn_reauthenticated".to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        target: Some(record.sid.clone()),
    };
    let amr = ["webauthn".to_string()];
    let updated_session = state
        .session_store
        .update_reauth(&ReauthUpdate {
            sid: &record.sid,
            expected_security_version: record.security_version,
            auth_time,
            acr: "webauthn",
            amr: &amr,
            security_version: result.security_version,
            csrf_token: &csrf_token,
            audit: &audit,
        })
        .await
        .map_err(|_| SessionApiError::Persistence)?;
    if !updated_session {
        return Err(SessionApiError::Unauthorized);
    }
    let mut updated = record.clone();
    updated.auth_time = auth_time;
    updated.acr = "webauthn".to_string();
    updated.amr = vec!["webauthn".to_string()];
    updated.security_version = result.security_version;
    updated.csrf_token = csrf_token;
    let context = session_context(&updated);
    Ok((no_store(), Json(session_json(&context))).into_response())
}
