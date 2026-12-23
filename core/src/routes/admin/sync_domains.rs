use super::shared::*;
use super::*;

pub(super) async fn list_sync_domains(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<SyncDomainListResponse>, ApiError> {
    authorize_management(&headers, &state).await?;
    let current_directory_revision = state
        .repository
        .current_directory_revision()
        .await
        .map_err(|_| ApiError::Persistence)?;
    let current_credential_revision = state
        .repository
        .current_credential_revision()
        .await
        .map_err(|_| ApiError::Persistence)?;
    let domains = state
        .repository
        .list_domains()
        .await
        .map_err(|_| ApiError::Persistence)?
        .into_iter()
        .map(|domain| SyncDomainResponse {
            domain_id: domain.id,
            enabled: domain.enabled,
            applied_directory_revision: domain.applied_directory_revision,
            applied_credential_revision: domain.applied_credential_revision,
            directory_lag: current_directory_revision
                .saturating_sub(domain.applied_directory_revision),
            credential_lag: current_credential_revision
                .saturating_sub(domain.applied_credential_revision),
        })
        .collect();

    Ok(Json(SyncDomainListResponse { domains }))
}

#[derive(Debug, Serialize)]
pub(super) struct SyncDomainListResponse {
    domains: Vec<SyncDomainResponse>,
}

#[derive(Debug, Serialize)]
pub(super) struct SyncDomainResponse {
    domain_id: String,
    enabled: bool,
    applied_directory_revision: u64,
    applied_credential_revision: u64,
    directory_lag: u64,
    credential_lag: u64,
}
