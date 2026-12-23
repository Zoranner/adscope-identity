use super::*;

impl OidcStore {
    pub async fn create_application(
        &self,
        id: &str,
        name: &str,
        now: i64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<ApplicationRecord> {
        let application = ApplicationRecord {
            id: id.to_string(),
            name: name.to_string(),
            created_at: now,
        };
        let transaction = self.db.begin().await?;
        exec(
            &transaction,
            "INSERT INTO applications (id, name, created_at) VALUES (?, ?, ?)",
            vec![
                application.id.clone().into(),
                application.name.clone().into(),
                application.created_at.into(),
            ],
        )
        .await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(application)
    }

    pub async fn get_application(&self, id: &str) -> anyhow::Result<Option<ApplicationRecord>> {
        let Some(row) = one(
            &self.db,
            "SELECT id, name, created_at FROM applications WHERE id = ?",
            vec![id.into()],
        )
        .await?
        else {
            return Ok(None);
        };
        Ok(Some(ApplicationRecord {
            id: row.try_get("", "id")?,
            name: row.try_get("", "name")?,
            created_at: row.try_get("", "created_at")?,
        }))
    }

    pub async fn list_applications(&self) -> anyhow::Result<Vec<ApplicationRecord>> {
        let rows = all(
            &self.db,
            "SELECT id, name, created_at FROM applications ORDER BY created_at, id",
            Vec::new(),
        )
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(ApplicationRecord {
                    id: row.try_get("", "id")?,
                    name: row.try_get("", "name")?,
                    created_at: row.try_get("", "created_at")?,
                })
            })
            .collect()
    }

    pub async fn create_client(
        &self,
        client: &ClientRecord,
        initial_secret_hash: Option<&str>,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        exec(
            &transaction,
            "INSERT INTO issuer_clients \
             (id, issuer, application_id, client_id, name, client_type, redirect_uris, \
              post_logout_redirect_uris, backchannel_logout_uri, allowed_scopes, \
              allowed_resources, allowed_groups, allow_refresh, can_introspect, trust_level, \
              trust_version, enabled, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                client.id.clone().into(),
                client.issuer.clone().into(),
                client.application_id.clone().into(),
                client.client_id.clone().into(),
                client.name.clone().into(),
                client.client_type.clone().into(),
                serde_json::to_string(&client.redirect_uris)?.into(),
                serde_json::to_string(&client.post_logout_redirect_uris)?.into(),
                client.backchannel_logout_uri.clone().into(),
                serde_json::to_string(&client.allowed_scopes)?.into(),
                serde_json::to_string(&client.allowed_resources)?.into(),
                serde_json::to_string(&client.allowed_groups)?.into(),
                client.allow_refresh.into(),
                client.can_introspect.into(),
                client.trust_level.clone().into(),
                (client.trust_version as i64).into(),
                client.enabled.into(),
                client.created_at.into(),
                client.updated_at.into(),
            ],
        )
        .await?;
        if let Some(secret_hash) = initial_secret_hash {
            exec(
                &transaction,
                "INSERT INTO client_secrets \
                 (issuer, client_id, secret_hash, state, created_at, retired_at) \
                 VALUES (?, ?, ?, 'current', ?, NULL)",
                vec![
                    client.issuer.clone().into(),
                    client.client_id.clone().into(),
                    secret_hash.to_string().into(),
                    client.created_at.into(),
                ],
            )
            .await?;
        }
        if let Some(audit) = audit {
            insert_audit(&transaction, client.created_at, audit).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn get_client_by_issuer_id(
        &self,
        issuer: &str,
        client_id: &str,
    ) -> anyhow::Result<Option<ClientRecord>> {
        let row = one(
            &self.db,
            &format!("{CLIENT_SELECT} WHERE issuer = ? AND client_id = ?"),
            vec![issuer.into(), client_id.into()],
        )
        .await?;
        row.map(row_to_client).transpose()
    }

    pub async fn get_client_by_id(&self, id: &str) -> anyhow::Result<Option<ClientRecord>> {
        let row = one(
            &self.db,
            &format!("{CLIENT_SELECT} WHERE id = ?"),
            vec![id.into()],
        )
        .await?;
        row.map(row_to_client).transpose()
    }

    pub async fn list_clients(&self) -> anyhow::Result<Vec<ClientRecord>> {
        let rows = all(
            &self.db,
            &format!("{CLIENT_SELECT} ORDER BY issuer, client_id"),
            Vec::new(),
        )
        .await?;
        rows.into_iter().map(row_to_client).collect()
    }

    pub async fn rotate_client_secret(
        &self,
        issuer: &str,
        client_id: &str,
        new_hash: &str,
        now: i64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        if one(
            &transaction,
            "SELECT id FROM issuer_clients WHERE issuer = ? AND client_id = ? FOR UPDATE",
            vec![issuer.into(), client_id.into()],
        )
        .await?
        .is_none()
        {
            transaction.rollback().await?;
            anyhow::bail!("client not found");
        }
        exec(
            &transaction,
            "UPDATE client_secrets SET state = 'retired', retired_at = ? \
             WHERE issuer = ? AND client_id = ? AND state = 'next'",
            vec![now.into(), issuer.into(), client_id.into()],
        )
        .await?;
        exec(
            &transaction,
            "UPDATE client_secrets SET state = 'next' \
             WHERE issuer = ? AND client_id = ? AND state = 'current'",
            vec![issuer.into(), client_id.into()],
        )
        .await?;
        exec(
            &transaction,
            "INSERT INTO client_secrets \
             (issuer, client_id, secret_hash, state, created_at, retired_at) \
             VALUES (?, ?, ?, 'current', ?, NULL)",
            vec![
                issuer.into(),
                client_id.into(),
                new_hash.to_string().into(),
                now.into(),
            ],
        )
        .await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn retire_next_client_secret(
        &self,
        issuer: &str,
        client_id: &str,
        now: i64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        if one(
            &transaction,
            "SELECT id FROM issuer_clients WHERE issuer = ? AND client_id = ? FOR UPDATE",
            vec![issuer.into(), client_id.into()],
        )
        .await?
        .is_none()
        {
            transaction.rollback().await?;
            return Ok(false);
        }
        let affected = exec(
            &transaction,
            "UPDATE client_secrets SET state = 'retired', retired_at = ? \
             WHERE issuer = ? AND client_id = ? AND state = 'next'",
            vec![now.into(), issuer.into(), client_id.into()],
        )
        .await?;
        if affected == 1
            && let Some(audit) = audit
        {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(affected == 1)
    }

    pub async fn update_client_with_revocation(
        &self,
        client: &ClientRecord,
        revoke_grants: bool,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<Vec<GrantRecord>> {
        let transaction = self.db.begin().await?;
        let affected = exec(
            &transaction,
            "UPDATE issuer_clients SET application_id = ?, name = ?, redirect_uris = ?, \
             post_logout_redirect_uris = ?, backchannel_logout_uri = ?, allowed_scopes = ?, \
             allowed_resources = ?, allowed_groups = ?, allow_refresh = ?, can_introspect = ?, \
             trust_level = ?, trust_version = ?, enabled = ?, updated_at = ? WHERE id = ?",
            vec![
                client.application_id.clone().into(),
                client.name.clone().into(),
                serde_json::to_string(&client.redirect_uris)?.into(),
                serde_json::to_string(&client.post_logout_redirect_uris)?.into(),
                client.backchannel_logout_uri.clone().into(),
                serde_json::to_string(&client.allowed_scopes)?.into(),
                serde_json::to_string(&client.allowed_resources)?.into(),
                serde_json::to_string(&client.allowed_groups)?.into(),
                client.allow_refresh.into(),
                client.can_introspect.into(),
                client.trust_level.clone().into(),
                (client.trust_version as i64).into(),
                client.enabled.into(),
                client.updated_at.into(),
                client.id.clone().into(),
            ],
        )
        .await?;
        if affected != 1 {
            transaction.rollback().await?;
            anyhow::bail!("client was not updated");
        }
        let mut revoked = Vec::new();
        if revoke_grants {
            let rows = all(
                &transaction,
                "SELECT grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
                 security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, \
                 revoked_at FROM grants \
                 WHERE issuer = ? AND client_id = ? AND revoked_at IS NULL FOR UPDATE",
                vec![
                    client.issuer.clone().into(),
                    client.client_id.clone().into(),
                ],
            )
            .await?;
            revoked = rows
                .into_iter()
                .map(row_to_grant)
                .collect::<anyhow::Result<Vec<_>>>()?;
            if !revoked.is_empty() {
                exec(
                    &transaction,
                    "UPDATE grants SET revoked_at = ? \
                     WHERE issuer = ? AND client_id = ? AND revoked_at IS NULL",
                    vec![
                        client.updated_at.into(),
                        client.issuer.clone().into(),
                        client.client_id.clone().into(),
                    ],
                )
                .await?;
                exec(
                    &transaction,
                    "UPDATE refresh_tokens SET state = 'revoked' \
                     WHERE issuer = ? AND client_id = ?",
                    vec![
                        client.issuer.clone().into(),
                        client.client_id.clone().into(),
                    ],
                )
                .await?;
                exec(
                    &transaction,
                    "UPDATE access_tokens SET revoked_at = ? \
                     WHERE issuer = ? AND client_id = ? AND revoked_at IS NULL",
                    vec![
                        client.updated_at.into(),
                        client.issuer.clone().into(),
                        client.client_id.clone().into(),
                    ],
                )
                .await?;
            }
        }
        if let Some(audit) = audit {
            insert_audit(&transaction, client.updated_at, audit).await?;
        }
        transaction.commit().await?;
        Ok(revoked)
    }

    pub async fn client_has_valid_secret(
        &self,
        issuer: &str,
        client_id: &str,
        secret: &str,
    ) -> anyhow::Result<bool> {
        let rows = all(
            &self.db,
            "SELECT secret_hash FROM client_secrets \
             WHERE issuer = ? AND client_id = ? AND state IN ('current', 'next')",
            vec![issuer.into(), client_id.into()],
        )
        .await?;
        let provided = sha256_token(secret);
        Ok(rows.iter().any(|row| {
            row.try_get::<String>("", "secret_hash")
                .map(|stored| constant_time_eq(stored.as_bytes(), provided.as_bytes()))
                .unwrap_or(false)
        }))
    }
}
