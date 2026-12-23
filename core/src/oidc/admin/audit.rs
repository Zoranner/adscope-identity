use super::shared::*;
use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct AuditQuery {
    limit: Option<usize>,
}

pub(super) async fn list_audit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AuditQuery>,
) -> Result<Response, OidcApiError> {
    let _ = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None, false).await?;
    let events = state
        .oidc_store
        .list_audit(query.limit.unwrap_or(100))
        .await
        .map_err(|_| OidcApiError::ServerError)?;
    Ok(no_store_json(json!({ "events": events })))
}
