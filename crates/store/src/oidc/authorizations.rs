use super::*;

impl OidcStore {
    pub async fn get_consent(
        &self,
        issuer: &str,
        person_id: &str,
        client_id: &str,
    ) -> anyhow::Result<Option<ConsentRecord>> {
        let Some(row) = one(
            &self.db,
            "SELECT issuer, person_id, client_id, scopes, trust_version, granted_at, revoked_at \
             FROM consents WHERE issuer = ? AND person_id = ? AND client_id = ?",
            vec![issuer.into(), person_id.into(), client_id.into()],
        )
        .await?
        else {
            return Ok(None);
        };
        Ok(Some(ConsentRecord {
            issuer: row.try_get("", "issuer")?,
            person_id: row.try_get("", "person_id")?,
            client_id: row.try_get("", "client_id")?,
            scopes: serde_json::from_str(&row.try_get::<String>("", "scopes")?)?,
            trust_version: row.try_get::<i64>("", "trust_version")?.max(0) as u64,
            granted_at: row.try_get("", "granted_at")?,
            revoked_at: row.try_get("", "revoked_at")?,
        }))
    }

    pub async fn list_consents(
        &self,
        issuer: &str,
        person_id: &str,
    ) -> anyhow::Result<Vec<ConsentRecord>> {
        let rows = all(
            &self.db,
            "SELECT issuer, person_id, client_id, scopes, trust_version, granted_at, revoked_at \
             FROM consents WHERE issuer = ? AND person_id = ? AND revoked_at IS NULL \
             ORDER BY client_id",
            vec![issuer.into(), person_id.into()],
        )
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(ConsentRecord {
                    issuer: row.try_get("", "issuer")?,
                    person_id: row.try_get("", "person_id")?,
                    client_id: row.try_get("", "client_id")?,
                    scopes: serde_json::from_str(&row.try_get::<String>("", "scopes")?)?,
                    trust_version: row.try_get::<i64>("", "trust_version")?.max(0) as u64,
                    granted_at: row.try_get("", "granted_at")?,
                    revoked_at: row.try_get("", "revoked_at")?,
                })
            })
            .collect()
    }

    pub async fn upsert_consent(
        &self,
        consent: &ConsentRecord,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        exec(
            &transaction,
            "INSERT INTO consents \
             (issuer, person_id, client_id, scopes, trust_version, granted_at, revoked_at) \
             VALUES (?, ?, ?, ?, ?, ?, NULL) \
             ON CONFLICT (issuer, person_id, client_id) DO UPDATE SET \
             scopes = excluded.scopes, trust_version = excluded.trust_version, \
             granted_at = excluded.granted_at, revoked_at = NULL",
            vec![
                consent.issuer.as_str().into(),
                consent.person_id.as_str().into(),
                consent.client_id.as_str().into(),
                serde_json::to_string(&consent.scopes)?.into(),
                (consent.trust_version as i64).into(),
                consent.granted_at.into(),
            ],
        )
        .await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, consent.granted_at, audit).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn insert_auth_request(&self, request: &AuthRequestRecord) -> anyhow::Result<()> {
        exec(
            &self.db,
            "INSERT INTO authorization_requests \
             (request_id, issuer, client_id, redirect_uri, scopes, state, nonce, code_challenge, \
              resource, prompt, max_age, acr_values, session_sid, person_id, csrf_token, \
              expires_at, used_at, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                request.request_id.clone().into(),
                request.issuer.clone().into(),
                request.client_id.clone().into(),
                request.redirect_uri.clone().into(),
                serde_json::to_string(&request.scopes)?.into(),
                request.state.clone().into(),
                request.nonce.clone().into(),
                request.code_challenge.clone().into(),
                request.resource.clone().into(),
                request.prompt.clone().into(),
                request.max_age.into(),
                request.acr_values.clone().into(),
                request.session_sid.clone().into(),
                request.person_id.clone().into(),
                request.csrf_token.clone().into(),
                request.expires_at.into(),
                request.used_at.into(),
                request.created_at.into(),
            ],
        )
        .await?;
        Ok(())
    }

    pub async fn get_auth_request(
        &self,
        request_id: &str,
    ) -> anyhow::Result<Option<AuthRequestRecord>> {
        let Some(row) = one(
            &self.db,
            "SELECT request_id, issuer, client_id, redirect_uri, scopes, state, nonce, \
             code_challenge, resource, prompt, max_age, acr_values, session_sid, person_id, \
             csrf_token, expires_at, used_at, created_at \
             FROM authorization_requests WHERE request_id = ?",
            vec![request_id.into()],
        )
        .await?
        else {
            return Ok(None);
        };
        Ok(Some(row_to_auth_request(row)?))
    }

    pub async fn mark_auth_request_used(&self, request_id: &str, now: i64) -> anyhow::Result<bool> {
        Ok(exec(
            &self.db,
            "UPDATE authorization_requests SET used_at = ? \
             WHERE request_id = ? AND used_at IS NULL AND expires_at >= ?",
            vec![now.into(), request_id.into(), now.into()],
        )
        .await?
            == 1)
    }

    pub async fn get_authorization_code(
        &self,
        code_hash: &str,
    ) -> anyhow::Result<Option<AuthorizationCodeRecord>> {
        let row = one(
            &self.db,
            "SELECT code_hash, issuer, client_id, person_id, session_sid, redirect_uri, scopes, \
             nonce, code_challenge, resource, auth_time, acr, amr, security_version, expires_at, \
             used_at, created_at FROM authorization_codes WHERE code_hash = ?",
            vec![code_hash.into()],
        )
        .await?;
        row.map(row_to_code).transpose()
    }

    pub async fn issue_code_with_audit(
        &self,
        code: &AuthorizationCodeRecord,
        audit: &AuditEventInput,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        insert_code_row(&transaction, code).await?;
        insert_audit(&transaction, code.created_at, audit).await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn complete_code_exchange(
        &self,
        command: CodeExchangeCommand<'_>,
    ) -> anyhow::Result<CodeExchangeOutcome> {
        let CodeExchangeCommand {
            code_hash,
            issuer,
            client_id,
            now,
            grant,
            access,
            refresh,
            audit,
        } = command;
        if grant.issuer != issuer
            || grant.client_id != client_id
            || grant.source_code_hash.as_deref() != Some(code_hash)
            || access.issuer != issuer
            || access.client_id != client_id
            || access.grant_id != grant.grant_id
            || refresh.is_some_and(|token| {
                token.issuer != issuer
                    || token.client_id != client_id
                    || token.grant_id != grant.grant_id
            })
        {
            anyhow::bail!("token exchange records do not match the authorization code");
        }
        let transaction = self.db.begin().await?;
        let Some(client_row) = one(
            &transaction,
            &format!("{CLIENT_SELECT} WHERE issuer = ? AND client_id = ? FOR UPDATE"),
            vec![issuer.into(), client_id.into()],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(CodeExchangeOutcome::Invalid);
        };
        let client = row_to_client(client_row)?;
        let Some(row) = one(
            &transaction,
            "SELECT code_hash, issuer, client_id, person_id, session_sid, redirect_uri, scopes, \
             nonce, code_challenge, resource, auth_time, acr, amr, security_version, expires_at, \
             used_at, created_at FROM authorization_codes \
             WHERE code_hash = ? AND issuer = ? AND client_id = ? FOR UPDATE",
            vec![code_hash.into(), issuer.into(), client_id.into()],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(CodeExchangeOutcome::Invalid);
        };
        let record = row_to_code(row)?;
        if record.used_at.is_some() {
            transaction.rollback().await?;
            return Ok(CodeExchangeOutcome::Replayed);
        }
        if record.expires_at < now || grant.person_id != record.person_id {
            transaction.rollback().await?;
            return Ok(CodeExchangeOutcome::Invalid);
        }
        if !client.enabled
            || record
                .scopes
                .iter()
                .any(|scope| !client.allowed_scopes.iter().any(|allowed| allowed == scope))
            || !client
                .redirect_uris
                .iter()
                .any(|uri| uri == &record.redirect_uri)
            || !client_allows_resource(&client, issuer, &record.resource)
        {
            transaction.rollback().await?;
            return Ok(CodeExchangeOutcome::Invalid);
        }
        let affected = exec(
            &transaction,
            "UPDATE authorization_codes SET used_at = ? \
             WHERE code_hash = ? AND used_at IS NULL AND expires_at >= ?",
            vec![now.into(), code_hash.into(), now.into()],
        )
        .await?;
        if affected != 1 {
            transaction.rollback().await?;
            return Ok(CodeExchangeOutcome::Replayed);
        }
        insert_grant_row(&transaction, grant).await?;
        insert_access_row(&transaction, access).await?;
        if let Some(refresh) = refresh {
            insert_refresh_row(&transaction, refresh).await?;
        }
        insert_audit(&transaction, now, audit).await?;
        transaction.commit().await?;
        Ok(CodeExchangeOutcome::Completed)
    }

    pub async fn complete_refresh_exchange(
        &self,
        command: RefreshExchangeCommand<'_>,
    ) -> anyhow::Result<RefreshExchangeOutcome> {
        let RefreshExchangeCommand {
            old_hash,
            issuer,
            client_id,
            now,
            new_refresh,
            access,
            audit,
            reuse_audit,
        } = command;
        let transaction = self.db.begin().await?;
        let Some(client_row) = one(
            &transaction,
            &format!("{CLIENT_SELECT} WHERE issuer = ? AND client_id = ? FOR UPDATE"),
            vec![issuer.into(), client_id.into()],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(RefreshExchangeOutcome::Invalid);
        };
        let client = row_to_client(client_row)?;
        if !client.enabled || !client.allow_refresh {
            transaction.rollback().await?;
            return Ok(RefreshExchangeOutcome::Invalid);
        }
        let Some(row) = one(
            &transaction,
            "SELECT token_hash, grant_id, issuer, client_id, state, issued_at, \
             idle_expires_at, absolute_expires_at, used_at, replaced_by \
             FROM refresh_tokens \
             WHERE token_hash = ? AND issuer = ? AND client_id = ? FOR UPDATE",
            vec![old_hash.into(), issuer.into(), client_id.into()],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(RefreshExchangeOutcome::Invalid);
        };
        let old = row_to_refresh(row)?;
        if old.state == "used" {
            exec(
                &transaction,
                "UPDATE grants SET revoked_at = ? WHERE grant_id = ? AND revoked_at IS NULL",
                vec![now.into(), old.grant_id.clone().into()],
            )
            .await?;
            exec(
                &transaction,
                "UPDATE refresh_tokens SET state = 'revoked' WHERE grant_id = ?",
                vec![old.grant_id.clone().into()],
            )
            .await?;
            exec(
                &transaction,
                "UPDATE access_tokens SET revoked_at = ? \
                 WHERE grant_id = ? AND revoked_at IS NULL",
                vec![now.into(), old.grant_id.clone().into()],
            )
            .await?;
            insert_audit(&transaction, now, reuse_audit).await?;
            transaction.commit().await?;
            return Ok(RefreshExchangeOutcome::Reused);
        }
        if old.state != "current" || now > old.idle_expires_at || now > old.absolute_expires_at {
            transaction.rollback().await?;
            return Ok(RefreshExchangeOutcome::Invalid);
        }
        let Some(grant_row) = one(
            &transaction,
            "SELECT grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
             security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, revoked_at \
             FROM grants WHERE grant_id = ? AND issuer = ? AND client_id = ? FOR UPDATE",
            vec![
                old.grant_id.clone().into(),
                issuer.into(),
                client_id.into(),
            ],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(RefreshExchangeOutcome::Invalid);
        };
        let grant = row_to_grant(grant_row)?;
        if grant.revoked_at.is_some()
            || grant
                .scopes
                .iter()
                .any(|scope| !client.allowed_scopes.iter().any(|allowed| allowed == scope))
            || !client_allows_resource(&client, issuer, &grant.resource)
        {
            transaction.rollback().await?;
            return Ok(RefreshExchangeOutcome::Invalid);
        }
        if new_refresh.grant_id != old.grant_id
            || new_refresh.issuer != issuer
            || new_refresh.client_id != client_id
            || access.issuer != issuer
            || access.client_id != client_id
            || access.grant_id != old.grant_id
        {
            transaction.rollback().await?;
            anyhow::bail!("refresh exchange records do not match the rotated token");
        }
        let affected = exec(
            &transaction,
            "UPDATE refresh_tokens SET state = 'used', used_at = ?, replaced_by = ? \
             WHERE token_hash = ? AND state = 'current'",
            vec![
                now.into(),
                new_refresh.token_hash.clone().into(),
                old_hash.into(),
            ],
        )
        .await?;
        if affected != 1 {
            transaction.rollback().await?;
            return Ok(RefreshExchangeOutcome::Reused);
        }
        insert_refresh_row(&transaction, new_refresh).await?;
        insert_access_row(&transaction, access).await?;
        insert_audit(&transaction, now, audit).await?;
        transaction.commit().await?;
        Ok(RefreshExchangeOutcome::Rotated)
    }
}
