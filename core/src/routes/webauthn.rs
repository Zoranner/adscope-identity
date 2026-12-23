use super::*;

pub(super) async fn list_webauthn_credentials(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let context = authenticate_session(&headers, &state).await?;
    let credentials = state
        .repository
        .list_webauthn_credentials(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?;
    Ok(Json(serde_json::json!({ "credentials": credentials })))
}

pub(super) async fn webauthn_register_options(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let context = authenticate_session(&headers, &state).await?;
    require_csrf(&headers, &context)?;
    let snapshot = state
        .repository
        .get_security_snapshot(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?;
    if !snapshot.exists || !snapshot.active {
        return Err(ApiError::Unauthorized);
    }
    let username = snapshot.username.unwrap_or_default();
    let display_name = snapshot.display_name.unwrap_or_else(|| username.clone());
    let challenge = random_challenge().map_err(|_| ApiError::Persistence)?;
    let stored = state
        .repository
        .create_webauthn_challenge(
            &context.person_id,
            &context.issuer,
            "registration",
            &challenge,
            CHALLENGE_TTL_SECONDS,
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let rp_id = rp_id(&context.issuer).map_err(|_| ApiError::BadRequest)?;
    let exclude_credentials = state
        .repository
        .list_webauthn_credentials(&context.person_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .into_iter()
        .map(|credential| {
            serde_json::json!({
                "type": "public-key",
                "id": credential.credential_id,
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(serde_json::json!({
        "challenge_id": stored.challenge_id,
        "publicKey": {
            "challenge": stored.challenge,
            "rp": {
                "name": RP_NAME,
                "id": rp_id,
            },
            "user": {
                "id": encode_base64url(context.person_id.as_bytes()),
                "name": username,
                "displayName": display_name,
            },
            "pubKeyCredParams": [
                { "type": "public-key", "alg": -7 }
            ],
            "timeout": CHALLENGE_TTL_SECONDS * 1000,
            "attestation": "none",
            "authenticatorSelection": {
                "userVerification": "required"
            },
            "excludeCredentials": exclude_credentials,
        }
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WebAuthnRegistrationCompleteRequest {
    challenge_id: String,
    credential_id: String,
    client_data_json: String,
    attestation_object: String,
    #[serde(default)]
    name: Option<String>,
}

pub(super) async fn webauthn_register_complete(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<WebAuthnRegistrationCompleteRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let context = authenticate_session(&headers, &state).await?;
    require_csrf(&headers, &context)?;
    let now = unix_seconds().map_err(|_| ApiError::Persistence)? as i64;
    let challenge = state
        .repository
        .consume_webauthn_challenge(
            &request.challenge_id,
            &context.person_id,
            &context.issuer,
            "registration",
            now,
        )
        .await
        .map_err(|_| ApiError::Persistence)?
        .ok_or(ApiError::Unauthorized)?;
    let verified = verify_registration(
        &challenge.challenge,
        &context.issuer,
        &request.credential_id,
        &request.client_data_json,
        &request.attestation_object,
    )
    .map_err(|_| ApiError::BadRequest)?;
    if state
        .repository
        .get_webauthn_credential(&context.person_id, &verified.credential_id)
        .await
        .map_err(|_| ApiError::Persistence)?
        .is_some()
    {
        return Err(ApiError::Conflict);
    }
    let name = request
        .name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(80)
        .collect::<String>();
    let name = if name.is_empty() {
        "安全密钥".to_string()
    } else {
        name
    };
    state
        .repository
        .create_webauthn_credential(
            adscope_store::WebAuthnCredentialRecord {
                credential_id: verified.credential_id.clone(),
                person_id: context.person_id.clone(),
                name: name.clone(),
                public_key: verified.public_key,
                sign_count: verified.sign_count,
                created_at: now,
                last_used_at: None,
            },
            Some(&adscope_store::AuditEventInput {
                issuer: Some(context.issuer.clone()),
                actor_person_id: Some(context.person_id.clone()),
                actor_client_id: None,
                action: "webauthn.credential_added".to_string(),
                outcome: "success".to_string(),
                reason_code: None,
                correlation_id: None,
                target: Some(verified.credential_id.clone()),
                metadata: None,
            }),
        )
        .await
        .map_err(|_| ApiError::Conflict)?;
    Ok(Json(serde_json::json!({
        "credential_id": verified.credential_id,
        "name": name,
        "sign_count": verified.sign_count,
    })))
}

pub(super) async fn delete_webauthn_credential(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(credential_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let context = authenticate_session(&headers, &state).await?;
    require_csrf(&headers, &context)?;
    let deleted = state
        .repository
        .delete_webauthn_credential(
            &context.person_id,
            &credential_id,
            Some(&adscope_store::AuditEventInput {
                issuer: Some(context.issuer.clone()),
                actor_person_id: Some(context.person_id.clone()),
                actor_client_id: None,
                action: "webauthn.credential_removed".to_string(),
                outcome: "success".to_string(),
                reason_code: None,
                correlation_id: None,
                target: Some(credential_id.clone()),
                metadata: None,
            }),
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    if !deleted {
        return Err(ApiError::NotFound);
    }
    let _ = state.session_api.revoke_person(&context.person_id).await;
    Ok(StatusCode::NO_CONTENT)
}
