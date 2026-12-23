use super::http_utils::*;
use super::*;

pub(super) async fn logout_get(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Result<Response, OidcApiError> {
    logout(&state, &headers, parse_query(uri.query())?, false).await
}

pub(super) async fn logout_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, OidcApiError> {
    if !has_form_content_type(&headers) || body.len() > OIDC_BODY_LIMIT_BYTES {
        return Err(OidcApiError::InvalidRequest);
    }
    logout(&state, &headers, parse_form(&body)?, true).await
}

async fn logout(
    state: &AppState,
    headers: &HeaderMap,
    fields: HashMap<String, String>,
    is_post: bool,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(headers, state)?;
    let rate_now = crate::oidc::crypto::now_unix_seconds();
    state
        .enforce_ip_rate_limit(&issuer, "logout", headers, rate_now)
        .await?;
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "id_token_hint" | "client_id" | "post_logout_redirect_uri" | "state" | "csrf_token"
        )
    }) {
        return Err(OidcApiError::InvalidRequest);
    }
    let hint = if let Some(hint) = fields.get("id_token_hint") {
        let claims = verify_jwt::<IdTokenClaims>(&state.oidc_store, &issuer, hint, None, false)
            .await
            .map_err(|_| OidcApiError::InvalidRequest)?;
        Some((claims.aud, claims.sid, claims.sub))
    } else {
        None
    };
    if fields.contains_key("post_logout_redirect_uri") && hint.is_none() {
        return Err(OidcApiError::InvalidRequest);
    }
    let client_id = fields
        .get("client_id")
        .cloned()
        .or_else(|| hint.as_ref().map(|(client_id, _, _)| client_id.clone()));
    if let (Some(requested), Some((hint_client, _, _))) = (fields.get("client_id"), &hint)
        && requested != hint_client
    {
        return Err(OidcApiError::InvalidRequest);
    }
    let client = match &client_id {
        Some(client_id) => state
            .oidc_store
            .get_client_by_issuer_id(&issuer, client_id)
            .await
            .map_err(|_| OidcApiError::ServerError)?,
        None => None,
    };
    if let Some(redirect_uri) = fields.get("post_logout_redirect_uri") {
        let Some(client) = &client else {
            return Err(OidcApiError::InvalidRequest);
        };
        if !client.enabled
            || !client
                .post_logout_redirect_uris
                .iter()
                .any(|uri| uri == redirect_uri)
        {
            return Err(OidcApiError::InvalidRequest);
        }
    }
    let now = crate::oidc::crypto::now_unix_seconds();
    let session = match single_header(headers, SESSION_TOKEN_HEADER) {
        Some(token) => state
            .session_validate_token(&issuer, token)
            .await
            .map_err(|_| OidcApiError::ServerError)?
            .filter(|session| session.issuer == issuer),
        None => None,
    };
    if let (Some(session), Some((_, hint_sid, hint_sub))) = (&session, &hint)
        && (&session.sid != hint_sid || &session.person_id != hint_sub)
    {
        return Err(OidcApiError::InvalidRequest);
    }
    if hint.is_none()
        && let Some(session) = &session
    {
        if !is_post {
            let csrf_token = session
                .csrf_token
                .chars()
                .filter(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
                })
                .collect::<String>();
            let page = format!(
                "<!doctype html><meta charset=\"utf-8\"><title>确认退出登录</title>\
                 <p>确认退出当前登录会话？</p>\
                 <form method=\"post\" action=\"/oauth2/logout\">\
                 <input type=\"hidden\" name=\"csrf_token\" value=\"{csrf_token}\">\
                 <button type=\"submit\">退出登录</button></form>"
            );
            return Ok((no_store(), Html(page)).into_response());
        }
        let provided = fields.get("csrf_token").ok_or(OidcApiError::Forbidden)?;
        if !constant_time_eq(provided.as_bytes(), session.csrf_token.as_bytes()) {
            return Err(OidcApiError::Forbidden);
        }
    }
    let sid = session
        .as_ref()
        .map(|session| session.sid.clone())
        .or_else(|| hint.as_ref().map(|(_, sid, _)| sid.clone()));
    if let Some(sid) = sid {
        state
            .session_revoke(&issuer, &sid)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
        notify_session_revoked(state, &issuer, &sid, now)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
        audit(
            state,
            ProtocolAudit {
                issuer: &issuer,
                actor_person_id: hint
                    .as_ref()
                    .map(|(_, _, sub)| sub.as_str())
                    .or_else(|| session.as_ref().map(|session| session.person_id.as_str())),
                actor_client_id: client_id.as_deref(),
                action: "logout",
                outcome: "success",
                reason_code: None,
                target: Some(&sid),
            },
        )
        .await;
    }
    let mut response = if hint.is_some()
        && let Some(redirect_uri) = fields.get("post_logout_redirect_uri")
    {
        let mut url = Url::parse(redirect_uri).map_err(|_| OidcApiError::InvalidRequest)?;
        if let Some(state_value) = fields.get("state") {
            url.query_pairs_mut().append_pair("state", state_value);
        }
        redirect(url.as_str())
    } else {
        (
            no_store(),
            Html("<!doctype html><meta charset=\"utf-8\"><title>已退出登录</title><p>已退出登录。</p>"),
        )
            .into_response()
    };
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static(
            "adscope_session=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0",
        ),
    );
    Ok(response)
}
