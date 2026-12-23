use super::*;

impl OidcStore {
    pub async fn revoke_grant_with_audit(
        &self,
        grant_id: &str,
        now: i64,
        audit: &AuditEventInput,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let affected = exec(
            &transaction,
            "UPDATE grants SET revoked_at = ? WHERE grant_id = ? AND revoked_at IS NULL",
            vec![now.into(), grant_id.into()],
        )
        .await?;
        if affected == 1 {
            exec(
                &transaction,
                "UPDATE refresh_tokens SET state = 'revoked' WHERE grant_id = ?",
                vec![grant_id.into()],
            )
            .await?;
            exec(
                &transaction,
                "UPDATE access_tokens SET revoked_at = ? \
                 WHERE grant_id = ? AND revoked_at IS NULL",
                vec![now.into(), grant_id.into()],
            )
            .await?;
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(affected == 1)
    }

    pub async fn revoke_access_token_with_audit(
        &self,
        jti: &str,
        client_id: &str,
        now: i64,
        audit: &AuditEventInput,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let affected = exec(
            &transaction,
            "UPDATE access_tokens SET revoked_at = ? \
             WHERE jti = ? AND client_id = ? AND revoked_at IS NULL",
            vec![now.into(), jti.into(), client_id.into()],
        )
        .await?;
        if affected == 1 {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(affected == 1)
    }

    pub async fn revoke_consent_and_grants(
        &self,
        issuer: &str,
        person_id: &str,
        client_id: &str,
        now: i64,
        audit: &AuditEventInput,
    ) -> anyhow::Result<Vec<GrantRecord>> {
        let transaction = self.db.begin().await?;
        exec(
            &transaction,
            "UPDATE consents SET revoked_at = ? \
             WHERE issuer = ? AND person_id = ? AND client_id = ? AND revoked_at IS NULL",
            vec![
                now.into(),
                issuer.into(),
                person_id.into(),
                client_id.into(),
            ],
        )
        .await?;
        let rows = all(
            &transaction,
            "SELECT grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
             security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, \
             revoked_at FROM grants \
             WHERE issuer = ? AND person_id = ? AND client_id = ? AND revoked_at IS NULL \
             FOR UPDATE",
            vec![issuer.into(), person_id.into(), client_id.into()],
        )
        .await?;
        let grants = rows
            .into_iter()
            .map(row_to_grant)
            .collect::<anyhow::Result<Vec<_>>>()?;
        if !grants.is_empty() {
            exec(
                &transaction,
                "UPDATE grants SET revoked_at = ? \
                 WHERE issuer = ? AND person_id = ? AND client_id = ? AND revoked_at IS NULL",
                vec![
                    now.into(),
                    issuer.into(),
                    person_id.into(),
                    client_id.into(),
                ],
            )
            .await?;
            exec(
                &transaction,
                "UPDATE refresh_tokens SET state = 'revoked' \
                 WHERE issuer = ? AND client_id = ? AND grant_id IN \
                 (SELECT grant_id FROM grants WHERE issuer = ? AND person_id = ? AND client_id = ?)",
                vec![
                    issuer.into(),
                    client_id.into(),
                    issuer.into(),
                    person_id.into(),
                    client_id.into(),
                ],
            )
            .await?;
            exec(
                &transaction,
                "UPDATE access_tokens SET revoked_at = ? \
                 WHERE issuer = ? AND client_id = ? AND grant_id IN \
                 (SELECT grant_id FROM grants WHERE issuer = ? AND person_id = ? AND client_id = ?) \
                 AND revoked_at IS NULL",
                vec![
                    now.into(),
                    issuer.into(),
                    client_id.into(),
                    issuer.into(),
                    person_id.into(),
                    client_id.into(),
                ],
            )
            .await?;
        }
        insert_audit(&transaction, now, audit).await?;
        transaction.commit().await?;
        Ok(grants)
    }
    pub async fn get_grant(&self, grant_id: &str) -> anyhow::Result<Option<GrantRecord>> {
        let row = one(
            &self.db,
            "SELECT grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
             security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, \
             revoked_at FROM grants WHERE grant_id = ?",
            vec![grant_id.into()],
        )
        .await?;
        row.map(row_to_grant).transpose()
    }

    pub async fn revoke_grants_for_session(
        &self,
        issuer: &str,
        sid: &str,
        now: i64,
    ) -> anyhow::Result<Vec<GrantRecord>> {
        self.revoke_grants_matching(
            "issuer = ? AND session_sid = ?",
            vec![issuer.into(), sid.into()],
            now,
        )
        .await
    }

    pub async fn list_grants_for_session(
        &self,
        issuer: &str,
        sid: &str,
    ) -> anyhow::Result<Vec<GrantRecord>> {
        let rows = all(
            &self.db,
            "SELECT grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
             security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, \
             revoked_at FROM grants WHERE issuer = ? AND session_sid = ?",
            vec![issuer.into(), sid.into()],
        )
        .await?;
        rows.into_iter().map(row_to_grant).collect()
    }

    pub async fn list_grants_for_person(
        &self,
        person_id: &str,
    ) -> anyhow::Result<Vec<GrantRecord>> {
        let rows = all(
            &self.db,
            "SELECT grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
             security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, \
             revoked_at FROM grants WHERE person_id = ?",
            vec![person_id.into()],
        )
        .await?;
        rows.into_iter().map(row_to_grant).collect()
    }

    pub async fn revoke_grants_for_source_code(
        &self,
        issuer: &str,
        code_hash: &str,
        now: i64,
    ) -> anyhow::Result<Vec<GrantRecord>> {
        self.revoke_grants_matching(
            "issuer = ? AND source_code_hash = ?",
            vec![issuer.into(), code_hash.into()],
            now,
        )
        .await
    }

    async fn revoke_grants_matching(
        &self,
        condition: &str,
        values: Vec<Value>,
        now: i64,
    ) -> anyhow::Result<Vec<GrantRecord>> {
        let transaction = self.db.begin().await?;
        let grants = revoke_grants_matching(&transaction, condition, values, now).await?;
        transaction.commit().await?;
        Ok(grants)
    }

    pub async fn find_refresh_token(
        &self,
        token_hash: &str,
    ) -> anyhow::Result<Option<RefreshTokenRecord>> {
        let row = one(
            &self.db,
            "SELECT token_hash, grant_id, issuer, client_id, state, issued_at, \
             idle_expires_at, absolute_expires_at, used_at, replaced_by \
             FROM refresh_tokens WHERE token_hash = ?",
            vec![token_hash.into()],
        )
        .await?;
        row.map(row_to_refresh).transpose()
    }

    pub async fn get_access_token(&self, jti: &str) -> anyhow::Result<Option<AccessTokenRecord>> {
        let row = one(
            &self.db,
            "SELECT jti, grant_id, issuer, client_id, person_id, scope, audience, issued_at, \
             expires_at, revoked_at FROM access_tokens WHERE jti = ?",
            vec![jti.into()],
        )
        .await?;
        row.map(|row| {
            Ok(AccessTokenRecord {
                jti: row.try_get("", "jti")?,
                grant_id: row.try_get("", "grant_id")?,
                issuer: row.try_get("", "issuer")?,
                client_id: row.try_get("", "client_id")?,
                person_id: row.try_get("", "person_id")?,
                scope: row.try_get("", "scope")?,
                audience: row.try_get("", "audience")?,
                issued_at: row.try_get("", "issued_at")?,
                expires_at: row.try_get("", "expires_at")?,
                revoked_at: row.try_get("", "revoked_at")?,
            })
        })
        .transpose()
    }
}

pub(crate) async fn revoke_grants_matching<C: ConnectionTrait>(
    connection: &C,
    condition: &str,
    values: Vec<Value>,
    now: i64,
) -> anyhow::Result<Vec<GrantRecord>> {
    let rows = all(
        connection,
        &format!(
            "SELECT grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
             security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, \
             revoked_at FROM grants WHERE {condition} AND revoked_at IS NULL"
        ),
        values.clone(),
    )
    .await?;
    let grants = rows
        .into_iter()
        .map(row_to_grant)
        .collect::<anyhow::Result<Vec<_>>>()?;
    if !grants.is_empty() {
        let mut update_values = values.clone();
        update_values.insert(0, now.into());
        exec(
            connection,
            &format!("UPDATE grants SET revoked_at = ? WHERE {condition} AND revoked_at IS NULL"),
            update_values,
        )
        .await?;
        let mut token_values = values;
        let mut access_values = Vec::with_capacity(token_values.len() + 1);
        access_values.push(now.into());
        access_values.extend(token_values.clone());
        token_values.insert(0, "revoked".into());
        exec(
            connection,
            &format!(
                "UPDATE refresh_tokens SET state = ? WHERE grant_id IN \
                 (SELECT grant_id FROM grants WHERE {condition})"
            ),
            token_values,
        )
        .await?;
        exec(
            connection,
            &format!(
                "UPDATE access_tokens SET revoked_at = ? WHERE grant_id IN \
                 (SELECT grant_id FROM grants WHERE {condition}) AND revoked_at IS NULL"
            ),
            access_values,
        )
        .await?;
    }
    Ok(grants)
}
