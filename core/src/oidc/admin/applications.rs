use super::shared::*;
use super::*;

pub(super) async fn list_issuers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, OidcApiError> {
    let _ = authorize_admin(&headers, &state, ALL_ADMIN_ROLES, None, false).await?;
    let issuers = state
        .config
        .issuers
        .issuers()
        .iter()
        .map(|issuer| issuer.as_str())
        .collect::<Vec<_>>();
    Ok(no_store_json(json!({ "issuers": issuers })))
}

pub(super) async fn list_applications(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, OidcApiError> {
    let _ = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None, false).await?;
    let applications = state
        .oidc_store
        .list_applications()
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok(no_store_json(json!({ "applications": applications })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateApplicationRequest {
    name: String,
}

pub(super) async fn create_application(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateApplicationRequest>,
) -> Result<Response, OidcApiError> {
    let (session, _) = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None, true).await?;
    validate_client_name(&request.name).map_err(|_| OidcApiError::InvalidRequest)?;
    let now = now_unix_seconds();
    let application_id = format!("app_{}", random_id());
    let audit_event = admin_audit_event(
        &session,
        "application.created",
        "success",
        Some(&application_id),
    );
    let application = state
        .oidc_store
        .create_application(
            &application_id,
            request.name.trim(),
            now,
            Some(&audit_event),
        )
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok(no_store_json(json!({ "application": application })))
}
