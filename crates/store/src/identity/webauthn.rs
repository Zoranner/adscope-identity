use super::*;

impl Repository {
    pub async fn create_webauthn_challenge(
        &self,
        person_id: &str,
        issuer: &str,
        purpose: &str,
        challenge: &str,
        ttl_seconds: u64,
    ) -> anyhow::Result<WebAuthnChallengeRecord> {
        let challenge_id = uuid::Uuid::new_v4().to_string();
        let expires_at = now_unix_seconds() + ttl_seconds as i64;
        let backend = self.db.get_database_backend();
        self.db
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "INSERT INTO webauthn_challenges \
                     (challenge_id, person_id, issuer, purpose, challenge, expires_at, used_at) \
                     VALUES (?, ?, ?, ?, ?, ?, NULL)",
                ),
                [
                    challenge_id.clone().into(),
                    person_id.into(),
                    issuer.into(),
                    purpose.into(),
                    challenge.into(),
                    expires_at.into(),
                ],
            ))
            .await?;
        Ok(WebAuthnChallengeRecord {
            challenge_id,
            person_id: person_id.to_string(),
            issuer: issuer.to_string(),
            purpose: purpose.to_string(),
            challenge: challenge.to_string(),
            expires_at,
            used_at: None,
        })
    }

    pub async fn consume_webauthn_challenge(
        &self,
        challenge_id: &str,
        person_id: &str,
        issuer: &str,
        purpose: &str,
        now: i64,
    ) -> anyhow::Result<Option<WebAuthnChallengeRecord>> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let result = transaction
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "UPDATE webauthn_challenges SET used_at = ? \
                     WHERE challenge_id = ? AND person_id = ? AND issuer = ? AND purpose = ? \
                     AND used_at IS NULL AND expires_at >= ?",
                ),
                [
                    now.into(),
                    challenge_id.into(),
                    person_id.into(),
                    issuer.into(),
                    purpose.into(),
                    now.into(),
                ],
            ))
            .await?;
        if result.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(None);
        }
        let row = transaction
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT challenge_id, person_id, issuer, purpose, challenge, expires_at, \
                     used_at FROM webauthn_challenges WHERE challenge_id = ?",
                ),
                [challenge_id.into()],
            ))
            .await?
            .ok_or_else(|| anyhow::anyhow!("consumed challenge disappeared"))?;
        transaction.commit().await?;
        Ok(Some(WebAuthnChallengeRecord {
            challenge_id: row.try_get("", "challenge_id")?,
            person_id: row.try_get("", "person_id")?,
            issuer: row.try_get("", "issuer")?,
            purpose: row.try_get("", "purpose")?,
            challenge: row.try_get("", "challenge")?,
            expires_at: row.try_get("", "expires_at")?,
            used_at: row.try_get("", "used_at")?,
        }))
    }

    pub async fn consume_webauthn_challenge_for_purpose(
        &self,
        challenge_id: &str,
        issuer: &str,
        purpose: &str,
        now: i64,
    ) -> anyhow::Result<Option<WebAuthnChallengeRecord>> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let result = transaction
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "UPDATE webauthn_challenges SET used_at = ? \
                     WHERE challenge_id = ? AND issuer = ? AND purpose = ? \
                     AND used_at IS NULL AND expires_at >= ?",
                ),
                [
                    now.into(),
                    challenge_id.into(),
                    issuer.into(),
                    purpose.into(),
                    now.into(),
                ],
            ))
            .await?;
        if result.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(None);
        }
        let row = transaction
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT challenge_id, person_id, issuer, purpose, challenge, expires_at, \
                     used_at FROM webauthn_challenges WHERE challenge_id = ?",
                ),
                [challenge_id.into()],
            ))
            .await?
            .ok_or_else(|| anyhow::anyhow!("consumed challenge disappeared"))?;
        transaction.commit().await?;
        Ok(Some(WebAuthnChallengeRecord {
            challenge_id: row.try_get("", "challenge_id")?,
            person_id: row.try_get("", "person_id")?,
            issuer: row.try_get("", "issuer")?,
            purpose: row.try_get("", "purpose")?,
            challenge: row.try_get("", "challenge")?,
            expires_at: row.try_get("", "expires_at")?,
            used_at: row.try_get("", "used_at")?,
        }))
    }

    pub async fn create_webauthn_credential(
        &self,
        record: WebAuthnCredentialRecord,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        transaction
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "INSERT INTO webauthn_credentials \
                     (credential_id, person_id, name, public_key, sign_count, created_at, \
                      last_used_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                ),
                [
                    record.credential_id.into(),
                    record.person_id.into(),
                    record.name.into(),
                    record.public_key.into(),
                    (record.sign_count as i64).into(),
                    record.created_at.into(),
                    record.last_used_at.into(),
                ],
            ))
            .await?;
        if let Some(audit) = audit {
            insert_audit_event_in_tx(&transaction, audit).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn get_webauthn_credential(
        &self,
        person_id: &str,
        credential_id: &str,
    ) -> anyhow::Result<Option<WebAuthnCredentialRecord>> {
        let backend = self.db.get_database_backend();
        let row = self
            .db
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT credential_id, person_id, name, public_key, sign_count, created_at, \
                     last_used_at FROM webauthn_credentials \
                     WHERE credential_id = ? AND person_id = ?",
                ),
                [credential_id.into(), person_id.into()],
            ))
            .await?;
        row.map(|row| {
            Ok(WebAuthnCredentialRecord {
                credential_id: row.try_get("", "credential_id")?,
                person_id: row.try_get("", "person_id")?,
                name: row.try_get("", "name")?,
                public_key: row.try_get("", "public_key")?,
                sign_count: i64_to_u64_revision(row.try_get("", "sign_count")?)?,
                created_at: row.try_get("", "created_at")?,
                last_used_at: row.try_get("", "last_used_at")?,
            })
        })
        .transpose()
    }

    pub async fn list_webauthn_credentials(
        &self,
        person_id: &str,
    ) -> anyhow::Result<Vec<WebAuthnCredentialSummary>> {
        let backend = self.db.get_database_backend();
        let rows = self
            .db
            .query_all_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT credential_id, name, sign_count, created_at, last_used_at \
                     FROM webauthn_credentials WHERE person_id = ? \
                     ORDER BY created_at, credential_id",
                ),
                [person_id.into()],
            ))
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(WebAuthnCredentialSummary {
                    credential_id: row.try_get("", "credential_id")?,
                    name: row.try_get("", "name")?,
                    sign_count: i64_to_u64_revision(row.try_get("", "sign_count")?)?,
                    created_at: row.try_get("", "created_at")?,
                    last_used_at: row.try_get("", "last_used_at")?,
                })
            })
            .collect()
    }

    pub async fn update_webauthn_credential_counter(
        &self,
        credential_id: &str,
        sign_count: u64,
        last_used_at: i64,
    ) -> anyhow::Result<()> {
        let backend = self.db.get_database_backend();
        self.db
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "UPDATE webauthn_credentials SET sign_count = ?, last_used_at = ? \
                     WHERE credential_id = ?",
                ),
                [
                    (sign_count as i64).into(),
                    last_used_at.into(),
                    credential_id.into(),
                ],
            ))
            .await?;
        Ok(())
    }

    pub async fn delete_webauthn_credential(
        &self,
        person_id: &str,
        credential_id: &str,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let result = transaction
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "DELETE FROM webauthn_credentials WHERE credential_id = ? AND person_id = ?",
                ),
                [credential_id.into(), person_id.into()],
            ))
            .await?;
        if result.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(false);
        }
        increment_security_version_in_tx(&transaction, person_id).await?;
        if let Some(audit) = audit {
            insert_audit_event_in_tx(&transaction, audit).await?;
        }
        transaction.commit().await?;
        Ok(true)
    }
}
