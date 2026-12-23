use super::*;

impl OidcStore {
    pub async fn insert_backchannel_task(
        &self,
        task: &BackchannelTaskRecord,
    ) -> anyhow::Result<()> {
        exec(
            &self.db,
            "INSERT INTO backchannel_tasks \
             (id, issuer, client_id, sid, person_id, logout_token, uri, attempts, \
              next_attempt_at, delivered_at, last_error) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT (issuer, client_id, sid) DO NOTHING",
            vec![
                task.id.clone().into(),
                task.issuer.clone().into(),
                task.client_id.clone().into(),
                task.sid.clone().into(),
                task.person_id.clone().into(),
                task.logout_token.clone().into(),
                task.uri.clone().into(),
                (task.attempts as i64).into(),
                task.next_attempt_at.into(),
                task.delivered_at.into(),
                task.last_error.clone().into(),
            ],
        )
        .await?;
        Ok(())
    }

    pub async fn pending_backchannel_tasks(
        &self,
        now: i64,
        limit: usize,
    ) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
        let rows = all(
            &self.db,
            "SELECT id, issuer, client_id, sid, person_id, logout_token, uri, attempts, \
             next_attempt_at, delivered_at, last_error FROM backchannel_tasks \
             WHERE delivered_at IS NULL AND next_attempt_at <= ? \
             ORDER BY next_attempt_at, id LIMIT ?",
            vec![now.into(), (limit.clamp(1, 200) as i64).into()],
        )
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(BackchannelTaskRecord {
                    id: row.try_get("", "id")?,
                    issuer: row.try_get("", "issuer")?,
                    client_id: row.try_get("", "client_id")?,
                    sid: row.try_get("", "sid")?,
                    person_id: row.try_get("", "person_id")?,
                    logout_token: row.try_get("", "logout_token")?,
                    uri: row.try_get("", "uri")?,
                    attempts: row.try_get::<i64>("", "attempts")?.max(0) as u64,
                    next_attempt_at: row.try_get("", "next_attempt_at")?,
                    delivered_at: row.try_get("", "delivered_at")?,
                    last_error: row.try_get("", "last_error")?,
                })
            })
            .collect()
    }

    pub async fn mark_backchannel_delivered(
        &self,
        id: &str,
        now: i64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<()> {
        let transaction = self.db.begin().await?;
        exec(
            &transaction,
            "UPDATE backchannel_tasks SET delivered_at = ?, attempts = attempts + 1, \
             last_error = NULL WHERE id = ?",
            vec![now.into(), id.into()],
        )
        .await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn mark_backchannel_failed(
        &self,
        id: &str,
        next_attempt_at: i64,
        error: &str,
        now: i64,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<()> {
        let error = error.chars().take(200).collect::<String>();
        let transaction = self.db.begin().await?;
        exec(
            &transaction,
            "UPDATE backchannel_tasks SET attempts = attempts + 1, next_attempt_at = ?, \
             last_error = ? WHERE id = ?",
            vec![next_attempt_at.into(), error.into(), id.into()],
        )
        .await?;
        if let Some(audit) = audit {
            insert_audit(&transaction, now, audit).await?;
        }
        transaction.commit().await?;
        Ok(())
    }
}
