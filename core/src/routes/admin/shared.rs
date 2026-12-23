use super::*;

pub(super) async fn authorize_management(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<SessionContext, ApiError> {
    authorize_admin(headers, state, DIRECTORY_ROLES, None).await
}

pub(super) async fn authorize_management_write(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<SessionContext, ApiError> {
    let context = authorize_management(headers, state).await?;
    require_csrf(headers, &context)?;
    Ok(context)
}
pub(super) fn admin_audit(
    context: &SessionContext,
    action: &str,
    outcome: &str,
    target: &str,
) -> AuditEventInput {
    AuditEventInput {
        issuer: Some(context.issuer.clone()),
        actor_person_id: Some(context.person_id.clone()),
        actor_client_id: None,
        action: action.to_string(),
        outcome: outcome.to_string(),
        reason_code: None,
        correlation_id: None,
        target: Some(target.to_string()),
        metadata: None,
    }
}
pub(super) fn no_store_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers
}
