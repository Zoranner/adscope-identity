use super::shared::*;
use super::*;

pub(super) async fn list_audit_events(
    headers: HeaderMap,
    State(state): State<AppState>,
    Query(query): Query<AuditQuery>,
) -> Result<(HeaderMap, Json<AuditListResponse>), ApiError> {
    let _context = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None).await?;
    let events = state
        .repository
        .list_audit_events(query.limit.unwrap_or(100))
        .await
        .map_err(|_| ApiError::Persistence)?;
    Ok((no_store_headers(), Json(AuditListResponse { events })))
}

#[derive(Debug, Deserialize)]
pub(super) struct AuditQuery {
    limit: Option<usize>,
}

#[derive(Debug, Serialize)]
pub(super) struct AuditListResponse {
    events: Vec<AuditEventRecord>,
}
