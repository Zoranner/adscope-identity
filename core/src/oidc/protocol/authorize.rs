use super::client_auth::claims_preview;
use super::grants::*;
use super::http_utils::*;
use super::*;

struct AuthParams {
    response_type: String,
    client_id: String,
    redirect_uri: String,
    scope: String,
    state: String,
    nonce: Option<String>,
    code_challenge: String,
    code_challenge_method: String,
    response_mode: Option<String>,
    prompt: Option<String>,
    max_age: Option<u64>,
    acr_values: Option<String>,
    resource: Option<String>,
}

impl AuthParams {
    fn from_map(fields: &HashMap<String, String>) -> Result<Self, OidcApiError> {
        let mut allowed = fields.clone();
        for unsupported in ["request", "request_uri", "claims"] {
            if allowed.remove(unsupported).is_some() {
                return Err(if unsupported == "request_uri" {
                    OidcApiError::RequestUriNotSupported
                } else {
                    OidcApiError::InvalidRequest
                });
            }
        }
        let take = |name: &str, allowed: &mut HashMap<String, String>| allowed.remove(name);
        let response_type =
            take("response_type", &mut allowed).ok_or(OidcApiError::InvalidRequest)?;
        let client_id = take("client_id", &mut allowed).ok_or(OidcApiError::InvalidRequest)?;
        let redirect_uri =
            take("redirect_uri", &mut allowed).ok_or(OidcApiError::InvalidRequest)?;
        let scope = take("scope", &mut allowed).ok_or(OidcApiError::InvalidRequest)?;
        let state = take("state", &mut allowed).ok_or(OidcApiError::InvalidRequest)?;
        let nonce = take("nonce", &mut allowed);
        let code_challenge =
            take("code_challenge", &mut allowed).ok_or(OidcApiError::InvalidRequest)?;
        let code_challenge_method =
            take("code_challenge_method", &mut allowed).ok_or(OidcApiError::InvalidRequest)?;
        let response_mode = take("response_mode", &mut allowed);
        let prompt = take("prompt", &mut allowed);
        let max_age = take("max_age", &mut allowed)
            .map(|value| {
                let max_age = value
                    .parse::<u64>()
                    .map_err(|_| OidcApiError::InvalidRequest)?;
                if max_age > i64::MAX as u64 {
                    return Err(OidcApiError::InvalidRequest);
                }
                Ok(max_age)
            })
            .transpose()?;
        let acr_values = take("acr_values", &mut allowed);
        let resource = take("resource", &mut allowed);
        if !allowed.is_empty() {
            return Err(OidcApiError::InvalidRequest);
        }
        Ok(Self {
            response_type,
            client_id,
            redirect_uri,
            scope,
            state,
            nonce,
            code_challenge,
            code_challenge_method,
            response_mode,
            prompt,
            max_age,
            acr_values,
            resource,
        })
    }
}

struct PromptFlags {
    none: bool,
    login: bool,
    consent: bool,
    select_account: bool,
}

fn parse_prompt(value: Option<&str>) -> Result<PromptFlags, OidcApiError> {
    let Some(value) = value else {
        return Ok(PromptFlags {
            none: false,
            login: false,
            consent: false,
            select_account: false,
        });
    };
    let values = value.split_whitespace().collect::<Vec<_>>();
    if values.is_empty()
        || values
            .iter()
            .any(|value| !matches!(*value, "none" | "login" | "consent" | "select_account"))
    {
        return Err(OidcApiError::InvalidRequest);
    }
    let none = values.contains(&"none");
    if none && values.len() != 1 {
        return Err(OidcApiError::InvalidRequest);
    }
    Ok(PromptFlags {
        none,
        login: values.contains(&"login"),
        consent: values.contains(&"consent"),
        select_account: values.contains(&"select_account"),
    })
}

pub(super) async fn authorize(
    State(state): State<AppState>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    let rate_now = crate::oidc::crypto::now_unix_seconds();
    state
        .enforce_ip_rate_limit(&issuer, "authorize", &headers, rate_now)
        .await?;
    let fields = parse_query(uri.query())?;
    if fields.contains_key("request_uri") {
        return Err(OidcApiError::RequestUriNotSupported);
    }
    if fields.contains_key("request") || fields.contains_key("claims") {
        return Err(OidcApiError::InvalidRequest);
    }
    let params = AuthParams::from_map(&fields)?;
    validate_client_id(&params.client_id).map_err(|_| OidcApiError::InvalidRequest)?;
    let client = state
        .oidc_store
        .get_client_by_issuer_id(&issuer, &params.client_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|client| client.enabled)
        .ok_or(OidcApiError::InvalidRequest)?;
    state
        .enforce_client_rate_limit(&issuer, &client.client_id, "authorize", rate_now)
        .await?;
    validate_redirect_match(&client.redirect_uris, &params.redirect_uri)
        .map_err(|_| OidcApiError::InvalidRequest)?;
    let state_valid = validate_state(&params.state).is_ok();
    let fail = |error: OidcApiError| -> Response {
        if state_valid {
            redirect_error(&params.redirect_uri, Some(&params.state), error.code())
        } else {
            OidcApiError::InvalidRequest.into_response()
        }
    };
    if params.response_type != "code" {
        return Ok(fail(OidcApiError::UnsupportedResponseType));
    }
    if !matches!(params.response_mode.as_deref(), None | Some("query")) {
        return Ok(fail(OidcApiError::InvalidRequest));
    }
    if validate_code_challenge(&params.code_challenge).is_err()
        || params.code_challenge_method != "S256"
    {
        return Ok(fail(OidcApiError::InvalidRequest));
    }
    if let Some(nonce) = &params.nonce
        && validate_nonce(nonce).is_err()
    {
        return Ok(fail(OidcApiError::InvalidRequest));
    }
    let scopes = match validate_scopes(&params.scope) {
        Ok(scopes) => scopes,
        Err(_) => return Ok(fail(OidcApiError::InvalidScope)),
    };
    if scopes
        .iter()
        .any(|scope| !client.allowed_scopes.iter().any(|allowed| allowed == scope))
    {
        return Ok(fail(OidcApiError::InvalidScope));
    }
    let prompt = match parse_prompt(params.prompt.as_deref()) {
        Ok(prompt) => prompt,
        Err(error) => return Ok(fail(error)),
    };
    if prompt.select_account {
        return Ok(fail(OidcApiError::AccountSelectionRequired));
    }
    let resource = match params.resource.as_deref() {
        Some(resource)
            if client
                .allowed_resources
                .iter()
                .any(|allowed| allowed == resource) =>
        {
            resource.to_string()
        }
        Some(_) => return Ok(fail(OidcApiError::InvalidRequest)),
        None => userinfo_audience(&issuer),
    };
    let acr_required = params
        .acr_values
        .as_deref()
        .is_some_and(|values| values.split_whitespace().any(|value| value == "webauthn"));

    let raw_query = uri
        .query()
        .map(|value| format!("?{value}"))
        .unwrap_or_default();
    let continue_path = format!("{}{raw_query}", uri.path());
    let session = match single_header(&headers, SESSION_TOKEN_HEADER) {
        Some(token) => state
            .session_validate_token(&issuer, token)
            .await
            .map_err(|_| OidcApiError::ServerError)?
            .filter(|session| session.issuer == issuer),
        None => None,
    };
    let Some(session) = session else {
        if prompt.none {
            return Ok(fail(OidcApiError::LoginRequired));
        }
        return Ok(redirect_to_login(&continue_path, prompt.login, None));
    };
    let snapshot = state
        .core_snapshot(&session.person_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if !snapshot.exists || !snapshot.active || snapshot.security_version != session.security_version
    {
        if prompt.none {
            return Ok(fail(OidcApiError::LoginRequired));
        }
        return Ok(redirect_to_login(&continue_path, false, None));
    }

    let now = crate::oidc::crypto::now_unix_seconds();
    let now_u64 = now.max(0) as u64;
    let too_old = params
        .max_age
        .is_some_and(|max_age| now_u64.saturating_sub(session.auth_time) > max_age);
    let needs_webauthn = acr_required && session.acr != "webauthn";
    if prompt.login || too_old || needs_webauthn {
        if prompt.none {
            return Ok(fail(OidcApiError::LoginRequired));
        }
        return Ok(redirect_to_login(
            &continue_path,
            true,
            needs_webauthn.then_some("webauthn"),
        ));
    }

    let trusted = client.is_trusted();
    let consent_needed = !trusted
        && !has_valid_consent(&state, &client, &session.person_id, &scopes)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
    if consent_needed || prompt.consent {
        if prompt.none {
            return Ok(fail(OidcApiError::ConsentRequired));
        }
        let request_id = random_urlsafe(18).map_err(|_| OidcApiError::ServerError)?;
        let csrf_token = random_urlsafe(32).map_err(|_| OidcApiError::ServerError)?;
        let request = AuthRequestRecord {
            request_id: request_id.clone(),
            issuer: issuer.clone(),
            client_id: client.client_id.clone(),
            redirect_uri: params.redirect_uri.clone(),
            scopes: scopes.clone(),
            state: params.state.clone(),
            nonce: params.nonce.clone(),
            code_challenge: params.code_challenge.clone(),
            resource: resource.clone(),
            prompt: params.prompt.clone(),
            max_age: params.max_age.map(|value| value as i64),
            acr_values: params.acr_values.clone(),
            session_sid: session.sid.clone(),
            person_id: session.person_id.clone(),
            csrf_token,
            expires_at: now + state.config.auth_request_ttl_seconds as i64,
            used_at: None,
            created_at: now,
        };
        state
            .oidc_store
            .insert_auth_request(&request)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
        return Ok(redirect(&format!(
            "/authorize?request_id={}",
            url_encode(&request_id)
        )));
    }

    let code = issue_code(
        &state,
        IssueCodeInput {
            issuer: &issuer,
            client: &client,
            session: &session,
            scopes: &scopes,
            redirect_uri: &params.redirect_uri,
            nonce: params.nonce.as_deref(),
            code_challenge: &params.code_challenge,
            resource: &resource,
            now,
        },
    )
    .await?;
    Ok(redirect_code(&params.redirect_uri, &code, &params.state))
}

#[derive(Debug, Deserialize)]
pub(super) struct ContextQuery {
    request_id: String,
}

pub(super) async fn authorize_context(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ContextQuery>,
) -> Result<Response, OidcApiError> {
    let issuer = request_issuer(&headers, &state)?;
    state
        .enforce_ip_rate_limit(
            &issuer,
            "authorize_context",
            &headers,
            crate::oidc::crypto::now_unix_seconds(),
        )
        .await?;
    let session = require_session(&state, &headers, &issuer).await?;
    let request = state
        .oidc_store
        .get_auth_request(&query.request_id)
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
    let client = state
        .oidc_store
        .get_client_by_issuer_id(&issuer, &request.client_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|client| client.enabled)
        .ok_or(OidcApiError::InvalidRequest)?;
    let snapshot = state
        .core_snapshot(&session.person_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if !snapshot.exists || !snapshot.active || snapshot.security_version != session.security_version
    {
        return Err(OidcApiError::Unauthorized);
    }
    Ok((
        no_store(),
        Json(json!({
            "request_id": request.request_id,
            "client_name": client.name,
            "user": {
                "person_id": snapshot.person_id,
                "username": snapshot.username.as_deref().unwrap_or_default(),
                "display_name": snapshot.display_name.as_deref().unwrap_or_default(),
            },
            "claims": claims_preview(&snapshot, &request.scopes, &client.allowed_groups),
            "scopes": request.scopes,
            "csrf_token": request.csrf_token,
        })),
    )
        .into_response())
}
