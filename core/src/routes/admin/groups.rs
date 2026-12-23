use super::shared::*;
use super::*;

pub(super) async fn list_groups(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<GroupListResponse>, ApiError> {
    authorize_management(&headers, &state).await?;
    let groups = state
        .repository
        .list_groups()
        .await
        .map_err(|_| ApiError::Persistence)?;

    Ok(Json(GroupListResponse { groups }))
}

pub(super) async fn create_group(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<GroupCreateRequest>,
) -> Result<Json<GroupUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    write_group(
        &state,
        &context,
        "group.created",
        Group {
            id: request.id,
            name: request.name,
            organizational_unit_id: request.organizational_unit_id,
            member_person_ids: Vec::new(),
            changed_revision: 0,
        },
    )
    .await
}

pub(super) async fn get_group(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(group_id): Path<String>,
) -> Result<Json<Group>, ApiError> {
    authorize_management(&headers, &state).await?;
    let group = state
        .repository
        .get_group(&group_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;

    Ok(Json(group))
}

pub(super) async fn update_group(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(group_id): Path<String>,
    Json(request): Json<GroupPatchRequest>,
) -> Result<Json<GroupUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let existing = state
        .repository
        .get_group(&group_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;
    write_group(
        &state,
        &context,
        "group.updated",
        Group {
            id: existing.id,
            name: request.name,
            organizational_unit_id: request.organizational_unit_id,
            member_person_ids: existing.member_person_ids,
            changed_revision: 0,
        },
    )
    .await
}

pub(super) async fn replace_group_members(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(group_id): Path<String>,
    Json(request): Json<GroupMembersRequest>,
) -> Result<Json<GroupUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let existing = state
        .repository
        .get_group(&group_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;
    write_group(
        &state,
        &context,
        "group.members_replaced",
        Group {
            id: existing.id,
            name: existing.name,
            organizational_unit_id: existing.organizational_unit_id,
            member_person_ids: request.member_person_ids,
            changed_revision: 0,
        },
    )
    .await
}

async fn write_group(
    state: &AppState,
    context: &SessionContext,
    action: &str,
    group: Group,
) -> Result<Json<GroupUpdateResponse>, ApiError> {
    let group_id = group.id.clone();
    let directory_revision = state
        .repository
        .upsert_directory_with_audit(
            Vec::new(),
            Vec::new(),
            vec![group],
            Some(&admin_audit(context, action, "success", &group_id)),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let group = state
        .repository
        .get_group(&group_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;

    Ok(Json(GroupUpdateResponse {
        group,
        directory_revision,
    }))
}

#[derive(Debug, Deserialize)]
pub(super) struct GroupCreateRequest {
    id: String,
    name: String,
    organizational_unit_id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct GroupPatchRequest {
    name: String,
    organizational_unit_id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct GroupMembersRequest {
    member_person_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct GroupListResponse {
    groups: Vec<Group>,
}

#[derive(Debug, Serialize)]
pub(super) struct GroupUpdateResponse {
    group: Group,
    directory_revision: u64,
}
