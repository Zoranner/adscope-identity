use super::http_utils::single_header;
use super::*;

pub(super) struct IssueCodeInput<'a> {
    pub(super) issuer: &'a str,
    pub(super) client: &'a ClientRecord,
    pub(super) session: &'a adscope_protocol::SessionContext,
    pub(super) scopes: &'a [String],
    pub(super) redirect_uri: &'a str,
    pub(super) nonce: Option<&'a str>,
    pub(super) code_challenge: &'a str,
    pub(super) resource: &'a str,
    pub(super) now: i64,
}

pub(super) async fn issue_code(
    state: &AppState,
    input: IssueCodeInput<'_>,
) -> Result<String, OidcApiError> {
    let IssueCodeInput {
        issuer,
        client,
        session,
        scopes,
        redirect_uri,
        nonce,
        code_challenge,
        resource,
        now,
    } = input;
    let code = random_urlsafe(32).map_err(|_| OidcApiError::ServerError)?;
    let record = AuthorizationCodeRecord {
        code_hash: sha256_token(&code),
        issuer: issuer.to_string(),
        client_id: client.client_id.clone(),
        person_id: session.person_id.clone(),
        session_sid: session.sid.clone(),
        redirect_uri: redirect_uri.to_string(),
        scopes: scopes.to_vec(),
        nonce: nonce.map(str::to_string),
        code_challenge: code_challenge.to_string(),
        resource: resource.to_string(),
        auth_time: session.auth_time as i64,
        acr: session.acr.clone(),
        amr: session.amr.clone(),
        security_version: session.security_version,
        expires_at: now + state.config.authorization_code_ttl_seconds as i64,
        used_at: None,
        created_at: now,
    };
    let event = AuditEventInput {
        issuer: Some(issuer.to_string()),
        actor_person_id: Some(session.person_id.clone()),
        actor_client_id: Some(client.client_id.clone()),
        action: "authorization.code_issued".to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        correlation_id: None,
        target: Some(session.sid.clone()),
        metadata: None,
    };
    state
        .oidc_store
        .issue_code_with_audit(&record, &event)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok(code)
}

pub(super) async fn has_valid_consent(
    state: &AppState,
    client: &ClientRecord,
    person_id: &str,
    scopes: &[String],
) -> anyhow::Result<bool> {
    let Some(consent) = state
        .oidc_store
        .get_consent(&client.issuer, person_id, &client.client_id)
        .await?
    else {
        return Ok(false);
    };
    if consent.revoked_at.is_some() || consent.trust_version != client.trust_version {
        return Ok(false);
    }
    Ok(scopes
        .iter()
        .all(|scope| consent.scopes.iter().any(|granted| granted == scope)))
}

pub(super) async fn access_token_active(
    state: &AppState,
    issuer: &str,
    claims: &AccessTokenClaims,
    now: i64,
) -> bool {
    let Some(access) = state
        .oidc_store
        .get_access_token(&claims.jti)
        .await
        .ok()
        .flatten()
    else {
        return false;
    };
    if access.revoked_at.is_some()
        || access.expires_at < now
        || access.grant_id != claims.grant_id
        || access.issuer != issuer
        || access.client_id != claims.client_id
        || access.audience != claims.aud
    {
        return false;
    }
    let Some(client) = state
        .oidc_store
        .get_client_by_issuer_id(issuer, &claims.client_id)
        .await
        .ok()
        .flatten()
    else {
        return false;
    };
    if !client.enabled {
        return false;
    }
    let Some(grant) = state
        .oidc_store
        .get_grant(&access.grant_id)
        .await
        .ok()
        .flatten()
    else {
        return false;
    };
    if grant.revoked_at.is_some() || grant.issuer != issuer {
        return false;
    }
    grant_session_and_person_active(state, issuer, &grant).await
}

pub(super) async fn grant_session_and_person_active(
    state: &AppState,
    issuer: &str,
    grant: &GrantRecord,
) -> bool {
    let Some(session) = state.session_get(&grant.session_sid).await.ok().flatten() else {
        return false;
    };
    if session.issuer != issuer
        || session.person_id != grant.person_id
        || session.security_version != grant.security_version
    {
        return false;
    }
    let Ok(snapshot) = state.core_snapshot(&grant.person_id).await else {
        return false;
    };
    snapshot.exists && snapshot.active && snapshot.security_version == grant.security_version
}

pub(super) fn client_can_audience(client: &ClientRecord, audience: &str) -> bool {
    audience == client.client_id
        || client
            .allowed_resources
            .iter()
            .any(|resource| resource == audience)
}

pub(super) async fn require_session(
    state: &AppState,
    headers: &HeaderMap,
    issuer: &str,
) -> Result<adscope_protocol::SessionContext, OidcApiError> {
    let token = single_header(headers, SESSION_TOKEN_HEADER).ok_or(OidcApiError::Unauthorized)?;
    state
        .session_validate_token(issuer, token)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|session| session.issuer == issuer)
        .ok_or(OidcApiError::Unauthorized)
}
