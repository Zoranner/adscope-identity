use super::shared::*;
use super::*;

use super::views::ClientView;

#[derive(Debug, Deserialize)]
pub(super) struct ClientListQuery {
    application_id: Option<String>,
}

pub(super) async fn list_clients(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ClientListQuery>,
) -> Result<Response, OidcApiError> {
    let scope = query.application_id.as_deref();
    let roles = if scope.is_some() {
        CLIENT_ADMIN_ROLES
    } else {
        IDENTITY_ADMIN_ROLES
    };
    let _ = authorize_admin(&headers, &state, roles, scope, false).await?;
    let mut clients = state
        .oidc_store
        .list_clients()
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if let Some(application_id) = query.application_id {
        clients.retain(|client| client.application_id.as_deref() == Some(application_id.as_str()));
    }
    let views = clients
        .into_iter()
        .map(ClientView::from)
        .collect::<Vec<_>>();
    Ok(no_store_json(json!({ "clients": views })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateClientRequest {
    issuer: String,
    #[serde(default)]
    application_id: Option<String>,
    name: String,
    client_type: String,
    redirect_uris: Vec<String>,
    #[serde(default)]
    post_logout_redirect_uris: Vec<String>,
    #[serde(default)]
    backchannel_logout_uri: Option<String>,
    allowed_scopes: Vec<String>,
    #[serde(default)]
    allowed_resources: Vec<String>,
    #[serde(default)]
    allowed_groups: Vec<String>,
    allow_refresh: bool,
    can_introspect: bool,
    trust_level: String,
    enabled: bool,
}

pub(super) async fn create_client(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateClientRequest>,
) -> Result<Response, OidcApiError> {
    if !state.config.issuers.contains(&request.issuer) {
        return Err(OidcApiError::InvalidRequest);
    }
    let scope = request.application_id.as_deref();
    let roles = if scope.is_some() {
        CLIENT_ADMIN_ROLES
    } else {
        IDENTITY_ADMIN_ROLES
    };
    let (session, _) = authorize_admin(&headers, &state, roles, scope, true).await?;
    if let Some(application_id) = scope
        && state
            .oidc_store
            .get_application(application_id)
            .await
            .map_err(|_| OidcApiError::ServerError)?
            .is_none()
    {
        return Err(OidcApiError::InvalidRequest);
    }
    validate_client_fields(ClientFields {
        name: &request.name,
        client_type: &request.client_type,
        redirect_uris: &request.redirect_uris,
        post_logout_redirect_uris: &request.post_logout_redirect_uris,
        backchannel_logout_uri: request.backchannel_logout_uri.as_deref(),
        allowed_scopes: &request.allowed_scopes,
        allowed_resources: &request.allowed_resources,
        allowed_groups: &request.allowed_groups,
        trust_level: &request.trust_level,
    })?;
    let now = now_unix_seconds();
    let client_id = format!(
        "client_{}",
        random_urlsafe(18).map_err(|_| OidcApiError::ServerError)?
    );
    let client = ClientRecord {
        id: format!("row_{}", random_id()),
        issuer: request.issuer,
        application_id: request.application_id,
        client_id,
        name: request.name.trim().to_string(),
        client_type: request.client_type,
        redirect_uris: request.redirect_uris,
        post_logout_redirect_uris: request.post_logout_redirect_uris,
        backchannel_logout_uri: request.backchannel_logout_uri,
        allowed_scopes: request.allowed_scopes,
        allowed_resources: request.allowed_resources,
        allowed_groups: request.allowed_groups,
        allow_refresh: request.allow_refresh,
        can_introspect: request.can_introspect,
        trust_level: request.trust_level,
        trust_version: 1,
        enabled: request.enabled,
        created_at: now,
        updated_at: now,
    };
    let secret = if client.is_confidential() {
        Some(random_urlsafe(32).map_err(|_| OidcApiError::ServerError)?)
    } else {
        None
    };
    let secret_hash = secret.as_deref().map(sha256_token);
    let audit_event = admin_audit_event(
        &session,
        "client.created",
        "success",
        Some(&client.client_id),
    );
    state
        .oidc_store
        .create_client(&client, secret_hash.as_deref(), Some(&audit_event))
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok(no_store_json(json!({
        "client": ClientView::from(client),
        "client_secret": secret,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateClientRequest {
    name: String,
    redirect_uris: Vec<String>,
    #[serde(default)]
    post_logout_redirect_uris: Vec<String>,
    #[serde(default)]
    backchannel_logout_uri: Option<String>,
    allowed_scopes: Vec<String>,
    #[serde(default)]
    allowed_resources: Vec<String>,
    #[serde(default)]
    allowed_groups: Vec<String>,
    allow_refresh: bool,
    can_introspect: bool,
    trust_level: String,
    enabled: bool,
}

async fn load_client_for_admin(state: &AppState, id: &str) -> Result<ClientRecord, OidcApiError> {
    state
        .oidc_store
        .get_client_by_id(id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .ok_or(OidcApiError::NotFound)
}

pub(super) async fn update_client(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(request): Json<UpdateClientRequest>,
) -> Result<Response, OidcApiError> {
    let existing = load_client_for_admin(&state, &id).await?;
    let roles = if existing.application_id.is_some() {
        CLIENT_ADMIN_ROLES
    } else {
        IDENTITY_ADMIN_ROLES
    };
    let (session, _) = authorize_admin(
        &headers,
        &state,
        roles,
        existing.application_id.as_deref(),
        true,
    )
    .await?;
    validate_client_fields(ClientFields {
        name: &request.name,
        client_type: &existing.client_type,
        redirect_uris: &request.redirect_uris,
        post_logout_redirect_uris: &request.post_logout_redirect_uris,
        backchannel_logout_uri: request.backchannel_logout_uri.as_deref(),
        allowed_scopes: &request.allowed_scopes,
        allowed_resources: &request.allowed_resources,
        allowed_groups: &request.allowed_groups,
        trust_level: &request.trust_level,
    })?;
    let mut updated = existing.clone();
    updated.name = request.name.trim().to_string();
    updated.redirect_uris = request.redirect_uris;
    updated.post_logout_redirect_uris = request.post_logout_redirect_uris;
    updated.backchannel_logout_uri = request.backchannel_logout_uri;
    updated.allowed_scopes = request.allowed_scopes;
    updated.allowed_resources = request.allowed_resources;
    updated.allowed_groups = request.allowed_groups;
    updated.allow_refresh = request.allow_refresh;
    updated.can_introspect = request.can_introspect;
    updated.trust_level = request.trust_level;
    updated.enabled = request.enabled;
    if existing.allowed_scopes != updated.allowed_scopes
        || existing.trust_level != updated.trust_level
    {
        updated.trust_version = existing.trust_version.saturating_add(1);
    }
    updated.updated_at = now_unix_seconds();
    let revoke_grants = (existing.enabled && !updated.enabled)
        || existing.allowed_scopes != updated.allowed_scopes
        || existing.trust_level != updated.trust_level;
    let action = if !updated.enabled {
        "client.disabled"
    } else if existing.allowed_scopes != updated.allowed_scopes
        || existing.trust_level != updated.trust_level
    {
        "client.trust_changed"
    } else {
        "client.updated"
    };
    let audit_event = admin_audit_event(&session, action, "success", Some(&updated.client_id));
    let revoked = state
        .oidc_store
        .update_client_with_revocation(&updated, revoke_grants, Some(&audit_event))
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if !revoked.is_empty() {
        enqueue_backchannel_for_grants(&state, &updated, revoked, updated.updated_at)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
    }
    Ok(no_store_json(
        json!({ "client": ClientView::from(updated) }),
    ))
}

pub(super) async fn rotate_secret(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, OidcApiError> {
    let client = load_client_for_admin(&state, &id).await?;
    let roles = if client.application_id.is_some() {
        CLIENT_ADMIN_ROLES
    } else {
        IDENTITY_ADMIN_ROLES
    };
    let (session, _) = authorize_admin(
        &headers,
        &state,
        roles,
        client.application_id.as_deref(),
        true,
    )
    .await?;
    if !client.is_confidential() {
        return Err(OidcApiError::Conflict);
    }
    let secret = random_urlsafe(32).map_err(|_| OidcApiError::ServerError)?;
    let secret_hash = sha256_token(&secret);
    let audit_event = admin_audit_event(
        &session,
        "client.secret_rotated",
        "success",
        Some(&client.client_id),
    );
    state
        .oidc_store
        .rotate_client_secret(
            &client.issuer,
            &client.client_id,
            &secret_hash,
            now_unix_seconds(),
            Some(&audit_event),
        )
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok(no_store_json(json!({
        "client_id": client.client_id,
        "client_secret": secret,
    })))
}

pub(super) async fn retire_next_secret(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, OidcApiError> {
    let client = load_client_for_admin(&state, &id).await?;
    let roles = if client.application_id.is_some() {
        CLIENT_ADMIN_ROLES
    } else {
        IDENTITY_ADMIN_ROLES
    };
    let (session, _) = authorize_admin(
        &headers,
        &state,
        roles,
        client.application_id.as_deref(),
        true,
    )
    .await?;
    let now = now_unix_seconds();
    let audit_event = admin_audit_event(
        &session,
        "client.secret_retired",
        "success",
        Some(&client.client_id),
    );
    let retired = state
        .oidc_store
        .retire_next_client_secret(&client.issuer, &client.client_id, now, Some(&audit_event))
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    if !retired {
        return Err(OidcApiError::NotFound);
    }
    Ok((no_store(), StatusCode::NO_CONTENT).into_response())
}
async fn enqueue_backchannel_for_grants(
    state: &AppState,
    client: &ClientRecord,
    grants: Vec<crate::oidc::store::GrantRecord>,
    now: i64,
) -> anyhow::Result<()> {
    let Some(uri) = client.backchannel_logout_uri.clone() else {
        return Ok(());
    };
    for grant in grants {
        let logout_token = tokens::issue_logout_token(
            state,
            &grant.issuer,
            &client.client_id,
            &grant.session_sid,
            &grant.person_id,
            now.max(0) as u64,
        )
        .await?;
        let task = BackchannelTaskRecord {
            id: format!("bc_{}", random_id()),
            issuer: grant.issuer.clone(),
            client_id: client.client_id.clone(),
            sid: grant.session_sid,
            person_id: grant.person_id,
            logout_token,
            uri: uri.clone(),
            attempts: 0,
            next_attempt_at: now,
            delivered_at: None,
            last_error: None,
        };
        state.oidc_store.insert_backchannel_task(&task).await?;
    }
    Ok(())
}

pub(super) struct ClientFields<'a> {
    name: &'a str,
    client_type: &'a str,
    redirect_uris: &'a [String],
    post_logout_redirect_uris: &'a [String],
    backchannel_logout_uri: Option<&'a str>,
    allowed_scopes: &'a [String],
    allowed_resources: &'a [String],
    allowed_groups: &'a [String],
    trust_level: &'a str,
}

fn validate_client_fields(fields: ClientFields<'_>) -> Result<(), OidcApiError> {
    let ClientFields {
        name,
        client_type,
        redirect_uris,
        post_logout_redirect_uris,
        backchannel_logout_uri,
        allowed_scopes,
        allowed_resources,
        allowed_groups,
        trust_level,
    } = fields;
    validate_client_name(name).map_err(|_| OidcApiError::InvalidRequest)?;
    if !matches!(client_type, "confidential" | "public") {
        return Err(OidcApiError::InvalidRequest);
    }
    validate_redirect_uris(client_type, redirect_uris).map_err(|_| OidcApiError::InvalidRequest)?;
    validate_post_logout_redirect_uris(post_logout_redirect_uris)
        .map_err(|_| OidcApiError::InvalidRequest)?;
    if let Some(uri) = backchannel_logout_uri {
        validate_backchannel_uri(uri).map_err(|_| OidcApiError::InvalidRequest)?;
    }
    if allowed_scopes.is_empty()
        || allowed_scopes.len() > 5
        || validate_scopes(&allowed_scopes.join(" ")).is_err()
    {
        return Err(OidcApiError::InvalidRequest);
    }
    if allowed_resources.len() > 20
        || allowed_resources.iter().any(|resource| {
            resource.is_empty() || resource.len() > 512 || resource.chars().any(char::is_whitespace)
        })
    {
        return Err(OidcApiError::InvalidRequest);
    }
    if allowed_groups.len() > 100
        || allowed_groups.iter().any(|group| {
            group.is_empty() || group.len() > 256 || group.chars().any(char::is_whitespace)
        })
    {
        return Err(OidcApiError::InvalidRequest);
    }
    if !matches!(trust_level, "standard" | "trusted") {
        return Err(OidcApiError::InvalidRequest);
    }
    Ok(())
}
