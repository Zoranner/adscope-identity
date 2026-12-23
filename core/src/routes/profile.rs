use super::*;

pub(super) async fn get_me(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<UserProfileResponse>, ApiError> {
    let context = authenticate_session(&headers, &state).await?;
    let user = state
        .repository
        .get_user(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .filter(|user| user.status == UserStatus::Active)
        .ok_or(ApiError::Unauthorized)?;
    let security_version = state
        .repository
        .get_security_version(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?;

    Ok(Json(UserProfileResponse::from_user(user, security_version)))
}

pub(super) async fn update_me_contact(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<UserContactPatchRequest>,
) -> Result<Json<UserContactUpdateResponse>, ApiError> {
    let context = authenticate_session(&headers, &state).await?;
    require_csrf(&headers, &context)?;
    let (user, directory_revision) = state
        .repository
        .update_user_contact(
            &context.person_id,
            UserContactPatch {
                email: request.email,
                mobile: request.mobile,
                telephone: request.telephone,
            },
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let security_version = state
        .repository
        .get_security_version(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?;

    Ok(Json(UserContactUpdateResponse {
        profile: UserProfileResponse::from_user(user, security_version),
        directory_revision,
    }))
}

pub(super) async fn change_me_password(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<PasswordChangeRequest>,
) -> Result<Json<PasswordChangeResponse>, ApiError> {
    let context = authenticate_session(&headers, &state).await?;
    require_csrf(&headers, &context)?;
    if !valid_password(&request.current_password) || !valid_password(&request.new_password) {
        return Err(ApiError::BadRequest);
    }
    let credential = state
        .repository
        .get_credential_record(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::Unauthorized)?;

    if !state
        .password_hash
        .verify(&request.current_password, &credential.password_verifier)
    {
        return Err(ApiError::Unauthorized);
    }

    let credential_revision = state
        .repository
        .change_user_password_with_audit(
            &context.person_id,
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
            Some(&adscope_store::AuditEventInput {
                issuer: Some(context.issuer.clone()),
                actor_person_id: Some(context.person_id.clone()),
                actor_client_id: None,
                action: "password.changed".to_string(),
                outcome: "success".to_string(),
                reason_code: None,
                correlation_id: None,
                target: Some(context.person_id.clone()),
                metadata: None,
            }),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let _ = state.session_api.revoke_person(&context.person_id).await;

    Ok(Json(PasswordChangeResponse {
        person_id: context.person_id,
        credential_revision,
    }))
}
