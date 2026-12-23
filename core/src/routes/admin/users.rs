use super::shared::*;
use super::*;

pub(super) async fn list_users(
    headers: HeaderMap,
    State(state): State<AppState>,
    Query(query): Query<UserListQuery>,
) -> Result<Json<UserListResponse>, ApiError> {
    authorize_management(&headers, &state).await?;
    let users = state
        .repository
        .list_users(UserListFilter {
            person_id: query.person_id,
            username: query.username,
            organizational_unit_id: query.organizational_unit_id,
            status: query.status,
        })
        .await
        .map_err(|_| ApiError::Persistence)?
        .into_iter()
        .map(UserProfileResponse::from)
        .collect();

    Ok(Json(UserListResponse { users }))
}

pub(super) async fn create_user(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<CreateUserRequest>,
) -> Result<Json<UserCreateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    if !valid_password(&request.initial_password) {
        return Err(ApiError::BadRequest);
    }
    let (display_name, surname, given_name) =
        resolve_person_name(request.display_name, request.surname, request.given_name);
    let user_patch = NewUserDirectory {
        username: request.username,
        display_name,
        surname,
        given_name,
        email: request.email,
        mobile: request.mobile,
        telephone: request.telephone,
        organizational_unit_id: request.organizational_unit_id,
        status: request.status,
    };
    let credential = UserCredentialInput {
        password_ciphertext: state
            .password_encryption
            .seal(&request.initial_password)
            .map_err(|_| ApiError::Persistence)?,
        password_verifier: state
            .password_hash
            .hash(&request.initial_password)
            .map_err(|_| ApiError::Persistence)?,
    };
    let mut audit = admin_audit(&context, "user.created", "success", "");
    audit.target = None;
    let (user, directory_revision, credential_revision) = state
        .repository
        .create_user_with_initial_credential_with_audit(
            UserCreateInput {
                directory: user_patch,
                credential,
            },
            Some(&audit),
        )
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::Conflict)?;

    Ok(Json(UserCreateResponse {
        user: UserProfileResponse::from(user),
        directory_revision,
        credential_revision,
    }))
}

pub(super) async fn get_user(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(person_id): Path<String>,
) -> Result<Json<UserProfileResponse>, ApiError> {
    authorize_management(&headers, &state).await?;
    let user = state
        .repository
        .get_user(&person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;

    Ok(Json(UserProfileResponse::from(user)))
}

pub(super) async fn delete_user(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(person_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let deleted = state
        .repository
        .delete_user_with_audit(
            &person_id,
            Some(&user_audit(&context, "user.deleted", "success", &person_id)),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    if deleted.is_none() {
        return Err(ApiError::NotFound);
    }
    let _ = state.session_api.revoke_person(&person_id).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn update_user(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(person_id): Path<String>,
    Json(request): Json<UpdateUserDirectoryRequest>,
) -> Result<Json<UserDirectoryUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let previous = state
        .repository
        .get_user(&person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;
    let (display_name, surname, given_name) =
        resolve_person_name(request.display_name, request.surname, request.given_name);
    let directory_revision = state
        .repository
        .upsert_directory_with_audit(
            Vec::new(),
            vec![UserDirectoryPatch {
                person_id: person_id.clone(),
                username: request.username,
                display_name,
                surname,
                given_name,
                email: request.email,
                mobile: request.mobile,
                telephone: request.telephone,
                organizational_unit_id: request.organizational_unit_id,
                status: request.status,
            }],
            Vec::new(),
            Some(&user_audit(&context, "user.updated", "success", &person_id)),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let user = state
        .repository
        .get_user(&person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;
    if previous.status == UserStatus::Active && user.status == UserStatus::Disabled {
        let _ = state.session_api.revoke_person(&person_id).await;
    }

    Ok(Json(UserDirectoryUpdateResponse {
        user: UserProfileResponse::from(user),
        directory_revision,
    }))
}

pub(super) async fn disable_user(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(person_id): Path<String>,
) -> Result<Json<UserDirectoryUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    set_user_status(&state, &context, &person_id, UserStatus::Disabled).await
}

pub(super) async fn enable_user(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(person_id): Path<String>,
) -> Result<Json<UserDirectoryUpdateResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    set_user_status(&state, &context, &person_id, UserStatus::Active).await
}

pub(super) async fn reset_user_password(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(person_id): Path<String>,
    Json(request): Json<PasswordResetRequest>,
) -> Result<Json<PasswordChangeResponse>, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    if !valid_password(&request.new_password) {
        return Err(ApiError::BadRequest);
    }
    if state
        .repository
        .get_user(&person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .is_none()
    {
        return Err(ApiError::NotFound);
    }
    let credential_revision = state
        .repository
        .change_user_password_with_audit(
            &person_id,
            UserCredentialInput {
                password_ciphertext: state
                    .password_encryption
                    .seal(&request.new_password)
                    .map_err(|_| ApiError::Persistence)?,
                password_verifier: state
                    .password_hash
                    .hash(&request.new_password)
                    .map_err(|_| ApiError::Persistence)?,
            },
            Some(&user_audit(
                &context,
                "password.reset",
                "success",
                &person_id,
            )),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let _ = state.session_api.revoke_person(&person_id).await;

    Ok(Json(PasswordChangeResponse {
        person_id,
        credential_revision,
    }))
}

pub(super) async fn revoke_user_sessions(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(person_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let context = authorize_management_write(&headers, &state).await?;
    let audit = user_audit(&context, "user.sessions_revoked", "success", &person_id);
    let Some(_) = state
        .repository
        .revoke_all_sessions_with_audit(&person_id, Some(&audit))
        .await
        .map_err(|_| ApiError::Persistence)?
    else {
        return Err(ApiError::NotFound);
    };
    let _ = state.session_api.revoke_person(&person_id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_user_status(
    state: &AppState,
    context: &SessionContext,
    person_id: &str,
    status: UserStatus,
) -> Result<Json<UserDirectoryUpdateResponse>, ApiError> {
    let audit = user_audit(
        context,
        if status == UserStatus::Disabled {
            "user.disabled"
        } else {
            "user.enabled"
        },
        "success",
        person_id,
    );
    let (user, directory_revision) = state
        .repository
        .set_user_status_with_audit(person_id, status, Some(&audit))
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::NotFound)?;
    if status == UserStatus::Disabled {
        let _ = state.session_api.revoke_person(person_id).await;
    }

    Ok(Json(UserDirectoryUpdateResponse {
        user: UserProfileResponse::from(user),
        directory_revision,
    }))
}

fn user_audit(
    context: &SessionContext,
    action: &str,
    outcome: &str,
    target: &str,
) -> AuditEventInput {
    admin_audit(context, action, outcome, target)
}
/// 姓名三件套：姓/名缺失时用显示名与空串兜底，显示名留空时由姓 + 名拼出。
fn resolve_person_name(
    display_name: Option<String>,
    surname: Option<String>,
    given_name: Option<String>,
) -> (String, String, String) {
    let trimmed = |value: Option<String>| value.unwrap_or_default().trim().to_string();
    let display_name = trimmed(display_name);
    let mut surname = trimmed(surname);
    let given_name = trimmed(given_name);

    if surname.is_empty() {
        surname = if display_name.is_empty() {
            String::new()
        } else {
            display_name.clone()
        };
    }
    let display_name = if display_name.is_empty() {
        format!("{surname}{given_name}")
    } else {
        display_name
    };

    (display_name, surname, given_name)
}
#[derive(Debug, Serialize)]
pub(super) struct UserProfileResponse {
    person_id: String,
    username: String,
    display_name: String,
    surname: String,
    given_name: String,
    email: Option<String>,
    mobile: Option<String>,
    telephone: Option<String>,
    organizational_unit_id: String,
    status: UserStatus,
}

impl From<User> for UserProfileResponse {
    fn from(user: User) -> Self {
        Self {
            person_id: user.person_id,
            username: user.username,
            display_name: user.display_name,
            surname: user.surname,
            given_name: user.given_name,
            email: user.email,
            mobile: user.mobile,
            telephone: user.telephone,
            organizational_unit_id: user.organizational_unit_id,
            status: user.status,
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct UserListQuery {
    person_id: Option<String>,
    username: Option<String>,
    organizational_unit_id: Option<String>,
    status: Option<UserStatus>,
}

#[derive(Debug, Serialize)]
pub(super) struct UserListResponse {
    users: Vec<UserProfileResponse>,
}

#[derive(Debug, Deserialize)]
pub(super) struct CreateUserRequest {
    username: String,
    /// 留空时由姓 + 名拼出来。
    #[serde(default)]
    display_name: Option<String>,
    /// 姓写 AD 的 sn；留空时回落到显示名。
    #[serde(default)]
    surname: Option<String>,
    /// 名写 AD 的 givenName。
    #[serde(default)]
    given_name: Option<String>,
    email: Option<String>,
    mobile: Option<String>,
    telephone: Option<String>,
    organizational_unit_id: String,
    status: UserStatus,
    initial_password: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct UpdateUserDirectoryRequest {
    username: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    surname: Option<String>,
    #[serde(default)]
    given_name: Option<String>,
    email: Option<String>,
    mobile: Option<String>,
    telephone: Option<String>,
    organizational_unit_id: String,
    status: UserStatus,
}

#[derive(Debug, Serialize)]
pub(super) struct UserCreateResponse {
    user: UserProfileResponse,
    directory_revision: u64,
    credential_revision: u64,
}

#[derive(Debug, Serialize)]
pub(super) struct UserDirectoryUpdateResponse {
    user: UserProfileResponse,
    directory_revision: u64,
}

#[derive(Debug, Deserialize)]
pub(super) struct PasswordResetRequest {
    new_password: String,
}
