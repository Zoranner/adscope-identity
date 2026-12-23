use super::shared::*;
use super::*;

pub(super) async fn list_domains(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<DomainListResponse>, ApiError> {
    authorize_management(&headers, &state).await?;
    let domains = state
        .repository
        .list_domains()
        .await
        .map_err(|_| ApiError::Persistence)?
        .into_iter()
        .map(DomainResponse::from)
        .collect();

    Ok(Json(DomainListResponse {
        domains,
        attribute_defaults: DomainAttributeDefaults::canonical(),
    }))
}

pub(super) async fn create_domain(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<CreateDomainRequest>,
) -> Result<(HeaderMap, Json<DomainKeyResponse>), ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let syncer_key = generate_syncer_key();
    let domain = state
        .repository
        .create_domain_with_audit(
            DomainRecord {
                id: request.id.clone(),
                name: request.name,
                enabled: request.enabled,
                mirror_root_dn: request.mirror_root_dn,
                quarantine_ou_dn: request.quarantine_ou_dn,
                upn_suffix: request.upn_suffix,
                person_id_attribute: attribute_or_default(
                    request.person_id_attribute,
                    DEFAULT_PERSON_ID_ATTRIBUTE,
                ),
                managed_group_id_attribute: attribute_or_default(
                    request.managed_group_id_attribute,
                    DEFAULT_MANAGED_GROUP_ID_ATTRIBUTE,
                ),
                syncer_key_hash: syncer_key_hash(&syncer_key),
                applied_directory_revision: 0,
                applied_credential_revision: 0,
            },
            Some(&admin_audit(
                &context,
                "domain.created",
                "success",
                &request.id,
            )),
        )
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::Conflict)?;

    Ok(domain_key_response(domain, syncer_key))
}

pub(super) async fn update_domain(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(domain_id): Path<String>,
    Json(request): Json<DomainPatchRequest>,
) -> Result<(HeaderMap, Json<DomainUpdateResponse>), ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let domain = state
        .repository
        .update_domain_with_audit(
            &domain_id,
            DomainPatch {
                name: Some(request.name),
                enabled: Some(request.enabled),
                mirror_root_dn: Some(request.mirror_root_dn),
                quarantine_ou_dn: Some(request.quarantine_ou_dn),
                upn_suffix: Some(request.upn_suffix),
                person_id_attribute: request
                    .person_id_attribute
                    .map(|value| attribute_or_default(Some(value), DEFAULT_PERSON_ID_ATTRIBUTE)),
                managed_group_id_attribute: request.managed_group_id_attribute.map(|value| {
                    attribute_or_default(Some(value), DEFAULT_MANAGED_GROUP_ID_ATTRIBUTE)
                }),
                syncer_key_hash: None,
            },
            Some(&admin_audit(
                &context,
                "domain.updated",
                "success",
                &domain_id,
            )),
        )
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;

    Ok(domain_update_response(domain))
}

pub(super) async fn reset_domain_syncer_key(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(domain_id): Path<String>,
) -> Result<(HeaderMap, Json<DomainKeyResponse>), ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let syncer_key = generate_syncer_key();
    let domain = state
        .repository
        .update_domain_with_audit(
            &domain_id,
            DomainPatch {
                syncer_key_hash: Some(syncer_key_hash(&syncer_key)),
                ..Default::default()
            },
            Some(&admin_audit(
                &context,
                "domain.syncer_key_reset",
                "success",
                &domain_id,
            )),
        )
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;

    Ok(domain_key_response(domain, syncer_key))
}

pub(super) async fn list_organizational_units(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<OrganizationalUnitListResponse>, ApiError> {
    authorize_management(&headers, &state).await?;
    let organizational_units = state
        .repository
        .list_organizational_units()
        .await
        .map_err(|_| ApiError::Persistence)?;

    Ok(Json(OrganizationalUnitListResponse {
        organizational_units,
    }))
}

pub(super) async fn create_organizational_unit(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<OrganizationalUnitRequest>,
) -> Result<Json<OrganizationalUnitUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    write_organizational_unit(
        &state,
        &context,
        "ou.created",
        request.id,
        request.name,
        request.parent_id,
    )
    .await
}

pub(super) async fn update_organizational_unit(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(ou_id): Path<String>,
    Json(request): Json<OrganizationalUnitPatchRequest>,
) -> Result<Json<OrganizationalUnitUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    write_organizational_unit(
        &state,
        &context,
        "ou.updated",
        ou_id,
        request.name,
        request.parent_id,
    )
    .await
}

pub(super) async fn delete_organizational_unit(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(ou_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    match state
        .repository
        .delete_ou_with_audit(
            &ou_id,
            Some(&admin_audit(&context, "ou.deleted", "success", &ou_id)),
        )
        .await
        .map_err(|_| ApiError::Persistence)?
    {
        DeleteOuOutcome::Deleted => Ok(StatusCode::NO_CONTENT),
        DeleteOuOutcome::NotFound => Err(ApiError::NotFound),
        DeleteOuOutcome::NotEmpty => Err(ApiError::Conflict),
    }
}

async fn write_organizational_unit(
    state: &AppState,
    context: &SessionContext,
    action: &str,
    id: String,
    name: String,
    parent_id: Option<String>,
) -> Result<Json<OrganizationalUnitUpdateResponse>, ApiError> {
    let directory_revision = state
        .repository
        .upsert_directory_with_audit(
            vec![OrganizationalUnit {
                id: id.clone(),
                name,
                parent_id,
                changed_revision: 0,
            }],
            Vec::new(),
            Vec::new(),
            Some(&admin_audit(context, action, "success", &id)),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let organizational_unit = state
        .repository
        .get_organizational_unit(&id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;

    Ok(Json(OrganizationalUnitUpdateResponse {
        organizational_unit,
        directory_revision,
    }))
}

#[derive(Debug, Serialize)]
pub(super) struct DomainResponse {
    id: String,
    name: String,
    enabled: bool,
    mirror_root_dn: String,
    quarantine_ou_dn: String,
    upn_suffix: String,
    person_id_attribute: String,
    managed_group_id_attribute: String,
    applied_directory_revision: u64,
    applied_credential_revision: u64,
}

impl From<DomainRecord> for DomainResponse {
    fn from(domain: DomainRecord) -> Self {
        Self {
            id: domain.id,
            name: domain.name,
            enabled: domain.enabled,
            mirror_root_dn: domain.mirror_root_dn,
            quarantine_ou_dn: domain.quarantine_ou_dn,
            upn_suffix: domain.upn_suffix,
            person_id_attribute: domain.person_id_attribute,
            managed_group_id_attribute: domain.managed_group_id_attribute,
            applied_directory_revision: domain.applied_directory_revision,
            applied_credential_revision: domain.applied_credential_revision,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct DomainListResponse {
    domains: Vec<DomainResponse>,
    /// 属性字段的默认值：表单用它做占位，留空时后端按这里回填。
    attribute_defaults: DomainAttributeDefaults,
}

#[derive(Debug, Serialize)]
pub(super) struct DomainAttributeDefaults {
    person_id_attribute: String,
    managed_group_id_attribute: String,
}

impl DomainAttributeDefaults {
    fn canonical() -> Self {
        Self {
            person_id_attribute: DEFAULT_PERSON_ID_ATTRIBUTE.to_string(),
            managed_group_id_attribute: DEFAULT_MANAGED_GROUP_ID_ATTRIBUTE.to_string(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct DomainKeyResponse {
    domain: DomainResponse,
    syncer_key: String,
}

#[derive(Debug, Serialize)]
pub(super) struct DomainUpdateResponse {
    domain: DomainResponse,
}

fn generate_syncer_key() -> String {
    hex::encode(XChaCha20Poly1305::generate_key(&mut OsRng))
}
fn domain_key_response(
    domain: DomainRecord,
    syncer_key: String,
) -> (HeaderMap, Json<DomainKeyResponse>) {
    (
        no_store_headers(),
        Json(DomainKeyResponse {
            domain: DomainResponse::from(domain),
            syncer_key,
        }),
    )
}

fn domain_update_response(domain: DomainRecord) -> (HeaderMap, Json<DomainUpdateResponse>) {
    (
        no_store_headers(),
        Json(DomainUpdateResponse {
            domain: DomainResponse::from(domain),
        }),
    )
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateDomainRequest {
    id: String,
    name: String,
    enabled: bool,
    mirror_root_dn: String,
    quarantine_ou_dn: String,
    upn_suffix: String,
    #[serde(default)]
    person_id_attribute: Option<String>,
    #[serde(default)]
    managed_group_id_attribute: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DomainPatchRequest {
    name: String,
    enabled: bool,
    mirror_root_dn: String,
    quarantine_ou_dn: String,
    upn_suffix: String,
    #[serde(default)]
    person_id_attribute: Option<String>,
    #[serde(default)]
    managed_group_id_attribute: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct OrganizationalUnitRequest {
    id: String,
    name: String,
    parent_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct OrganizationalUnitPatchRequest {
    name: String,
    parent_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct OrganizationalUnitListResponse {
    organizational_units: Vec<OrganizationalUnit>,
}

#[derive(Debug, Serialize)]
pub(super) struct OrganizationalUnitUpdateResponse {
    organizational_unit: OrganizationalUnit,
    directory_revision: u64,
}
