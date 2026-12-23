use super::shared::*;
use super::*;

pub(super) async fn admin_session(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<AdminSessionResponse>, ApiError> {
    let context = authorize_admin(&headers, &state, ALL_ADMIN_ROLES, None).await?;
    let roles = state
        .repository
        .list_roles(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .into_iter()
        .map(RoleResponse::from)
        .collect();
    Ok(Json(AdminSessionResponse {
        person_id: context.person_id,
        roles,
        csrf_token: context.csrf_token,
    }))
}

pub(super) async fn list_roles(
    headers: HeaderMap,
    State(state): State<AppState>,
    Query(query): Query<RoleListQuery>,
) -> Result<Json<RoleListResponse>, ApiError> {
    let _context = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None).await?;
    let person_id = query.person_id.ok_or(ApiError::BadRequest)?;
    let roles = state
        .repository
        .list_roles(&person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .into_iter()
        .map(RoleResponse::from)
        .collect();
    Ok(Json(RoleListResponse { roles }))
}

pub(super) async fn assign_role(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<AssignRoleRequest>,
) -> Result<Json<RoleResponse>, ApiError> {
    let context = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None).await?;
    require_csrf(&headers, &context)?;
    if request.role == AdminRole::ApplicationAdmin
        && request
            .scope_id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
    {
        return Err(ApiError::BadRequest);
    }
    if state
        .repository
        .get_user(&request.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .is_none()
    {
        return Err(ApiError::NotFound);
    }
    let audit = admin_audit(
        &context,
        "role.assigned",
        "success",
        &format!("{}:{}", request.person_id, request.role),
    );
    state
        .repository
        .assign_role(
            &request.person_id,
            request.role,
            request.scope_id.as_deref(),
            Some(&audit),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    Ok(Json(RoleResponse {
        person_id: request.person_id,
        role: request.role,
        scope_id: if request.role == AdminRole::ApplicationAdmin {
            request.scope_id
        } else {
            None
        },
    }))
}

pub(super) async fn revoke_role(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path((person_id, role)): Path<(String, String)>,
    Query(query): Query<RoleScopeQuery>,
) -> Result<StatusCode, ApiError> {
    let context = authorize_admin(&headers, &state, IDENTITY_ADMIN_ROLES, None).await?;
    require_csrf(&headers, &context)?;
    let role = role
        .parse::<AdminRole>()
        .map_err(|_| ApiError::BadRequest)?;
    let audit = admin_audit(
        &context,
        "role.revoked",
        "success",
        &format!("{person_id}:{role}"),
    );
    let removed = state
        .repository
        .revoke_role(&person_id, role, query.scope_id.as_deref(), Some(&audit))
        .await
        .map_err(|_| ApiError::Persistence)?;
    if !removed {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

fn role_response(record: PersonRoleRecord) -> RoleResponse {
    RoleResponse {
        person_id: record.person_id,
        role: record.role,
        scope_id: record.scope_id,
    }
}

impl From<PersonRoleRecord> for RoleResponse {
    fn from(record: PersonRoleRecord) -> Self {
        role_response(record)
    }
}
#[derive(Debug, Serialize)]
pub(super) struct AdminSessionResponse {
    person_id: String,
    roles: Vec<RoleResponse>,
    csrf_token: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct RoleResponse {
    person_id: String,
    role: AdminRole,
    scope_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RoleListQuery {
    person_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct RoleListResponse {
    roles: Vec<RoleResponse>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AssignRoleRequest {
    person_id: String,
    role: AdminRole,
    #[serde(default)]
    scope_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RoleScopeQuery {
    scope_id: Option<String>,
}
