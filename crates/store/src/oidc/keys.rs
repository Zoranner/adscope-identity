use super::*;

impl OidcStore {
    pub async fn insert_signing_key(
        &self,
        key: &SigningKeyRecord,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        exec(
            &transaction,
            "INSERT INTO issuer_signing_keys \
             (issuer, kid, state, public_jwk, private_key_ciphertext, root_key_id, \
              created_at, activated_at, retired_at, revoked_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                key.issuer.clone().into(),
                key.kid.clone().into(),
                key.state.clone().into(),
                key.public_jwk.clone().into(),
                key.private_key_ciphertext.clone().into(),
                key.root_key_id.clone().into(),
                key.created_at.into(),
                key.activated_at.into(),
                key.retired_at.into(),
                key.revoked_at.into(),
            ],
        )
        .await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, key.created_at, audit).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn get_signing_key(
        &self,
        issuer: &str,
        kid: &str,
    ) -> anyhow::Result<Option<SigningKeyRecord>> {
        let row = one(
            &self.db,
            &format!("{KEY_SELECT} WHERE issuer = ? AND kid = ?"),
            vec![issuer.into(), kid.into()],
        )
        .await?;
        row.map(row_to_key).transpose()
    }

    pub async fn get_active_signing_key(
        &self,
        issuer: &str,
    ) -> anyhow::Result<Option<SigningKeyRecord>> {
        let row = one(
            &self.db,
            &format!("{KEY_SELECT} WHERE issuer = ? AND state = 'active' LIMIT 1"),
            vec![issuer.into()],
        )
        .await?;
        row.map(row_to_key).transpose()
    }

    pub async fn list_jwks_signing_keys(
        &self,
        issuer: &str,
    ) -> anyhow::Result<Vec<SigningKeyRecord>> {
        let rows = all(
            &self.db,
            &format!(
                "{KEY_SELECT} WHERE issuer = ? AND state IN ('pending', 'active', 'retiring') \
                 ORDER BY created_at, kid"
            ),
            vec![issuer.into()],
        )
        .await?;
        rows.into_iter().map(row_to_key).collect()
    }

    pub async fn list_signing_keys(&self, issuer: &str) -> anyhow::Result<Vec<SigningKeyRecord>> {
        let rows = all(
            &self.db,
            &format!("{KEY_SELECT} WHERE issuer = ? ORDER BY created_at, kid"),
            vec![issuer.into()],
        )
        .await?;
        rows.into_iter().map(row_to_key).collect()
    }

    pub async fn activate_pending_key(
        &self,
        issuer: &str,
        kid: &str,
        now: i64,
        min_pending_seconds: u64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let Some(target) = one(
            &transaction,
            "SELECT state, created_at FROM issuer_signing_keys \
             WHERE issuer = ? AND kid = ? FOR UPDATE",
            vec![issuer.into(), kid.into()],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(false);
        };
        if target.try_get::<String>("", "state")? != "pending" {
            transaction.rollback().await?;
            return Ok(false);
        }
        let created_at: i64 = target.try_get("", "created_at")?;
        if now < created_at.saturating_add(min_pending_seconds as i64) {
            transaction.rollback().await?;
            return Ok(false);
        }
        let _ = one(
            &transaction,
            "SELECT kid FROM issuer_signing_keys \
             WHERE issuer = ? AND state = 'active' FOR UPDATE",
            vec![issuer.into()],
        )
        .await?;
        exec(
            &transaction,
            "UPDATE issuer_signing_keys SET state = 'retiring' \
             WHERE issuer = ? AND state = 'active'",
            vec![issuer.into()],
        )
        .await?;
        let affected = exec(
            &transaction,
            "UPDATE issuer_signing_keys SET state = 'active', activated_at = ? \
             WHERE issuer = ? AND kid = ? AND state = 'pending'",
            vec![now.into(), issuer.into(), kid.into()],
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

    pub async fn retire_signing_key(
        &self,
        issuer: &str,
        kid: &str,
        now: i64,
        min_retiring_seconds: u64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let Some(target) = one(
            &transaction,
            "SELECT state FROM issuer_signing_keys WHERE issuer = ? AND kid = ? FOR UPDATE",
            vec![issuer.into(), kid.into()],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(false);
        };
        let state: String = target.try_get("", "state")?;
        if state == "retiring" {
            if let Some(active) = one(
                &transaction,
                "SELECT activated_at FROM issuer_signing_keys \
                 WHERE issuer = ? AND state = 'active' FOR UPDATE",
                vec![issuer.into()],
            )
            .await?
            {
                let activated_at: Option<i64> = active.try_get("", "activated_at")?;
                if now
                    < activated_at
                        .unwrap_or(now)
                        .saturating_add(min_retiring_seconds as i64)
                {
                    transaction.rollback().await?;
                    return Ok(false);
                }
            }
        } else if state != "pending" {
            transaction.rollback().await?;
            return Ok(false);
        }
        let affected = exec(
            &transaction,
            "UPDATE issuer_signing_keys SET state = 'retired', retired_at = ? \
             WHERE issuer = ? AND kid = ? AND state = ?",
            vec![now.into(), issuer.into(), kid.into(), state.into()],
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

    pub async fn revoke_signing_key(
        &self,
        issuer: &str,
        kid: &str,
        replacement: Option<&SigningKeyRecord>,
        now: i64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let Some(row) = one(
            &transaction,
            "SELECT state FROM issuer_signing_keys WHERE issuer = ? AND kid = ? FOR UPDATE",
            vec![issuer.into(), kid.into()],
        )
        .await?
        else {
            transaction.rollback().await?;
            return Ok(false);
        };
        let state: String = row.try_get("", "state")?;
        if state == "revoked" {
            transaction.rollback().await?;
            return Ok(false);
        }
        let affected = exec(
            &transaction,
            "UPDATE issuer_signing_keys SET state = 'revoked', revoked_at = ? \
             WHERE issuer = ? AND kid = ?",
            vec![now.into(), issuer.into(), kid.into()],
        )
        .await?;
        if state == "active"
            && let Some(replacement) = replacement
        {
            exec(
                &transaction,
                "INSERT INTO issuer_signing_keys \
                     (issuer, kid, state, public_jwk, private_key_ciphertext, root_key_id, \
                      created_at, activated_at, retired_at, revoked_at) \
                     VALUES (?, ?, 'active', ?, ?, ?, ?, ?, NULL, NULL)",
                vec![
                    replacement.issuer.clone().into(),
                    replacement.kid.clone().into(),
                    replacement.public_jwk.clone().into(),
                    replacement.private_key_ciphertext.clone().into(),
                    replacement.root_key_id.clone().into(),
                    replacement.created_at.into(),
                    replacement.activated_at.unwrap_or(now).into(),
                ],
            )
            .await?;
        }
        if let Some(audit) = audit {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(affected == 1)
    }

    pub async fn reencrypt_signing_keys(
        &self,
        updates: &[(String, String, String, String)],
        now: i64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<u64> {
        let transaction = self.db.begin().await?;
        let mut updated = 0u64;
        for (issuer, kid, ciphertext, root_key_id) in updates {
            updated += exec(
                &transaction,
                "UPDATE issuer_signing_keys SET private_key_ciphertext = ?, root_key_id = ? \
                 WHERE issuer = ? AND kid = ?",
                vec![
                    ciphertext.clone().into(),
                    root_key_id.clone().into(),
                    issuer.clone().into(),
                    kid.clone().into(),
                ],
            )
            .await?;
        }
        if let Some(audit) = audit {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(updated)
    }
}
