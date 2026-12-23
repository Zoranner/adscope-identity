use super::grants::*;
use super::http_utils::*;
use super::*;

#[derive(Debug, Deserialize)]
struct DecisionForm {
    request_id: String,
    csrf_token: String,
    decision: String,
}

pub(super) async fn confirm_authorization(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    state
        .enforce_ip_rate_limit(
            &issuer,
            "authorize_confirm",
            &headers,
            crate::oidc::crypto::now_unix_seconds(),
        )
        .await?;
    if !has_form_content_type(&headers) || body.len() > OIDC_BODY_LIMIT_BYTES {
        return Err(OidcApiError::InvalidRequest);
    }
    let fields = parse_form(&body)?;
    let form: DecisionForm = form_into(fields)?;
    let session = require_session(&state, &headers, &issuer).await?;
    let request = state
        .oidc_store
        .get_auth_request(&form.request_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|request| {
            request.issuer == issuer
                && request.used_at.is_none()
                && request.expires_at >= crate::oidc::crypto::now_unix_seconds()
                && request.session_sid == session.sid
                && request.person_id == session.person_id
        })
        .ok_or(OidcApiError::InvalidRequest)?;
    if !constant_time_eq(form.csrf_token.as_bytes(), request.csrf_token.as_bytes()) {
        return Err(OidcApiError::Forbidden);
    }
    let now = crate::oidc::crypto::now_unix_seconds();
    let decision = form.decision.as_str();
    if !matches!(decision, "approve" | "cancel") {
        return Err(OidcApiError::InvalidRequest);
    }
    let client = if decision == "approve" {
        let client = state
            .oidc_store
            .get_client_by_issuer_id(&issuer, &request.client_id)
            .await
            .map_err(|_| OidcApiError::ServerError)?
            .filter(|client| client.enabled)
            .ok_or(OidcApiError::InvalidGrant)?;
        if request
            .scopes
            .iter()
            .any(|scope| !client.allowed_scopes.iter().any(|allowed| allowed == scope))
            || !client
                .redirect_uris
                .iter()
                .any(|uri| uri == &request.redirect_uri)
            || !client_allows_resource(&client, &issuer, &request.resource)
        {
            return Err(OidcApiError::InvalidRequest);
        }
        let now_u64 = now.max(0) as u64;
        let too_old = request.max_age.is_some_and(|max_age| {
            max_age < 0 || now_u64.saturating_sub(session.auth_time) > max_age as u64
        });
        let webauthn_required = request
            .acr_values
            .as_deref()
            .is_some_and(|values| values.split_whitespace().any(|value| value == "webauthn"));
        if too_old || (webauthn_required && session.acr != "webauthn") {
            return Err(OidcApiError::LoginRequired);
        }
        Some(client)
    } else {
        None
    };
    if !state
        .oidc_store
        .mark_auth_request_used(&request.request_id, now)
        .await
        .map_err(|_| OidcApiError::ServerError)?
    {
        return Err(OidcApiError::InvalidRequest);
    }
    match (decision, client) {
        ("approve", Some(client)) => {
            if !client.is_trusted() {
                let consent_audit = AuditEventInput {
                    issuer: Some(issuer.clone()),
                    actor_person_id: Some(session.person_id.clone()),
                    actor_client_id: Some(client.client_id.clone()),
                    action: "consent.granted".to_string(),
                    outcome: "success".to_string(),
                    reason_code: None,
                    correlation_id: None,
                    target: Some(client.client_id.clone()),
                    metadata: None,
                };
                let consent = ConsentRecord {
                    issuer: issuer.clone(),
                    person_id: session.person_id.clone(),
                    client_id: client.client_id.clone(),
                    scopes: request.scopes.clone(),
                    trust_version: client.trust_version,
                    granted_at: now,
                    revoked_at: None,
                };
                state
                    .oidc_store
                    .upsert_consent(&consent, Some(&consent_audit))
                    .await
                    .map_err(|_| OidcApiError::ServerError)?;
            }
            let code = issue_code(
                &state,
                IssueCodeInput {
                    issuer: &issuer,
                    client: &client,
                    session: &session,
                    scopes: &request.scopes,
                    redirect_uri: &request.redirect_uri,
                    nonce: request.nonce.as_deref(),
                    code_challenge: &request.code_challenge,
                    resource: &request.resource,
                    now,
                },
            )
            .await?;
            audit(
                &state,
                ProtocolAudit {
                    issuer: &issuer,
                    actor_person_id: Some(&session.person_id),
                    actor_client_id: Some(&client.client_id),
                    action: "authorization.approved",
                    outcome: "success",
                    reason_code: None,
                    target: Some(&session.sid),
                },
            )
            .await;
            Ok(redirect_code(&request.redirect_uri, &code, &request.state))
        }
        ("cancel", _) => {
            audit(
                &state,
                ProtocolAudit {
                    issuer: &issuer,
                    actor_person_id: Some(&session.person_id),
                    actor_client_id: Some(&request.client_id),
                    action: "authorization.denied",
                    outcome: "success",
                    reason_code: None,
                    target: Some(&session.sid),
                },
            )
            .await;
            Ok(redirect_error(
                &request.redirect_uri,
                Some(&request.state),
                "access_denied",
            ))
        }
        _ => Err(OidcApiError::InvalidRequest),
    }
}
