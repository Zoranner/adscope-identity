use super::*;

pub(super) async fn authorize_admin(
    headers: &HeaderMap,
    state: &AppState,
    roles: &[AdminRole],
    scope_id: Option<&str>,
    mutation: bool,
) -> Result<(SessionContext, String), OidcApiError> {
    let issuer = state
        .config
        .issuers
        .request_issuer(headers)
        .ok_or(OidcApiError::NotFound)?
        .to_string();
    let token = single_header(headers, SESSION_TOKEN_HEADER).ok_or(OidcApiError::Unauthorized)?;
    let session = state
        .session_validate_token(&issuer, token)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|session| session.issuer == issuer)
        .ok_or(OidcApiError::Unauthorized)?;
    let now = now_unix_seconds();
    let now = now.max(0) as u64;
    let fresh = session.acr == "webauthn"
        && session.auth_time <= now.saturating_add(30)
        && now.saturating_sub(session.auth_time) <= state.config.admin_reauth_window_seconds;
    if !fresh {
        return Err(OidcApiError::ReauthRequired);
    }
    if mutation {
        let csrf = single_header(headers, CSRF_HEADER).ok_or(OidcApiError::Forbidden)?;
        if !constant_time_eq(csrf.as_bytes(), session.csrf_token.as_bytes()) {
            return Err(OidcApiError::Forbidden);
        }
    }
    let mut authorized = false;
    for role in roles {
        if state
            .core_authorize(&session.person_id, *role, scope_id)
            .await
            .map_err(|_| OidcApiError::ServerError)?
        {
            authorized = true;
            break;
        }
    }
    if !authorized {
        return Err(OidcApiError::Forbidden);
    }
    Ok((session, issuer))
}

pub(super) fn admin_audit_event(
    session: &SessionContext,
    action: &str,
    outcome: &str,
    target: Option<&str>,
) -> AuditEventInput {
    AuditEventInput {
        issuer: Some(session.issuer.clone()),
        actor_person_id: Some(session.person_id.clone()),
        actor_client_id: None,
        action: action.to_string(),
        outcome: outcome.to_string(),
        reason_code: None,
        correlation_id: None,
        target: target.map(str::to_string),
        metadata: None,
    }
}
pub(super) fn no_store() -> [(header::HeaderName, &'static str); 1] {
    [(header::CACHE_CONTROL, "no-store")]
}

pub(super) fn no_store_json(value: serde_json::Value) -> Response {
    (no_store(), Json(value)).into_response()
}

pub(super) fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}
