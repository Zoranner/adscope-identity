use super::*;

pub(super) async fn syncer_sync(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<SyncerSyncRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let domain = authorize_domain_syncer(
        &state.repository,
        &request.domain_id,
        syncer_key_from_headers(&headers),
    )
    .await?;

    let directory = state
        .repository
        .list_directory_changed_after(
            &request.domain_id,
            request.applied_directory_revision,
            request.rebuild_directory,
            state.batch_limit,
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let credential_ciphertexts = state
        .repository
        .list_credentials_changed_after(
            &request.domain_id,
            request.applied_credential_revision,
            request.rebuild_credentials,
            state.batch_limit,
        )
        .await
        .map_err(|_| ApiError::Persistence)?;
    let credentials = open_credential_batch_for_syncer(
        credential_ciphertexts,
        state.password_encryption.as_ref(),
    )?;

    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(SyncerSyncResponse {
            directory,
            credentials,
            directory_config: DomainDirectoryConfig {
                domain_id: domain.id,
                mirror_root_dn: domain.mirror_root_dn,
                quarantine_ou_dn: domain.quarantine_ou_dn,
                upn_suffix: domain.upn_suffix,
                person_id_attribute: domain.person_id_attribute,
                managed_group_id_attribute: domain.managed_group_id_attribute,
            },
        }),
    ))
}

pub(super) async fn syncer_confirm(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(request): Json<SyncerConfirmRequest>,
) -> Result<Json<SyncerConfirmResponse>, ApiError> {
    authorize_domain_syncer(
        &state.repository,
        &request.domain_id,
        syncer_key_from_headers(&headers),
    )
    .await?;

    if request.success {
        match request.channel {
            SyncChannel::Directory => {
                state
                    .repository
                    .confirm_directory_revision(&request.domain_id, request.target_revision)
                    .await
                    .map_err(|_| ApiError::Persistence)?;
            }
            SyncChannel::Credential => {
                state
                    .repository
                    .confirm_credential_revision(&request.domain_id, request.target_revision)
                    .await
                    .map_err(|_| ApiError::Persistence)?;
            }
        }
    }

    Ok(Json(SyncerConfirmResponse { accepted: true }))
}

fn open_credential_batch_for_syncer(
    batch: CredentialCiphertextBatch,
    password_encryption: &dyn PasswordEncryption,
) -> Result<CredentialBatch, ApiError> {
    let credentials = batch
        .credentials
        .into_iter()
        .map(|credential| {
            Ok(CredentialEntry {
                person_id: credential.person_id,
                plaintext_password: open_password_for_syncer(
                    &credential.password_ciphertext,
                    password_encryption,
                )
                .ok_or(ApiError::Persistence)?,
                status: credential.status,
                changed_revision: credential.changed_revision,
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;

    Ok(CredentialBatch {
        server_revision: batch.server_revision,
        batch_revision: batch.batch_revision,
        credentials,
        has_more: batch.has_more,
    })
}

fn open_password_for_syncer(
    ciphertext: &str,
    password_encryption: &dyn PasswordEncryption,
) -> Option<String> {
    password_encryption.open(ciphertext).ok()
}
