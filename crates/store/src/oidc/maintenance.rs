use super::*;

impl OidcStore {
    pub async fn check_rate_limit(
        &self,
        limit_key: &str,
        limit: u64,
        window_seconds: u64,
        now: i64,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let existing = one(
            &transaction,
            "SELECT window_started_at, request_count FROM rate_limits \
             WHERE limit_key = ? FOR UPDATE",
            vec![limit_key.into()],
        )
        .await?;
        let (window_started_at, request_count) = match existing {
            Some(row) => {
                let started: i64 = row.try_get("", "window_started_at")?;
                let count: i64 = row.try_get("", "request_count")?;
                if now >= started.saturating_add(window_seconds as i64) {
                    (now, 1_i64)
                } else {
                    (started, count.saturating_add(1))
                }
            }
            None => (now, 1_i64),
        };
        exec(
            &transaction,
            "INSERT INTO rate_limits (limit_key, window_started_at, request_count) \
             VALUES (?, ?, ?) \
             ON CONFLICT (limit_key) DO UPDATE SET \
             window_started_at = excluded.window_started_at, \
             request_count = excluded.request_count",
            vec![
                limit_key.into(),
                window_started_at.into(),
                request_count.into(),
            ],
        )
        .await?;
        transaction.commit().await?;
        Ok(request_count <= limit as i64)
    }

    pub async fn purge_expired(&self, now: i64) -> anyhow::Result<()> {
        let retention_cutoff = now.saturating_sub(86_400);
        exec(
            &self.db,
            "DELETE FROM authorization_requests WHERE expires_at < ?",
            vec![retention_cutoff.into()],
        )
        .await?;
        exec(
            &self.db,
            "DELETE FROM authorization_codes WHERE expires_at < ?",
            vec![retention_cutoff.into()],
        )
        .await?;
        exec(
            &self.db,
            "DELETE FROM access_tokens WHERE expires_at < ?",
            vec![retention_cutoff.into()],
        )
        .await?;
        exec(
            &self.db,
            "DELETE FROM refresh_tokens WHERE absolute_expires_at < ?",
            vec![retention_cutoff.into()],
        )
        .await?;
        exec(
            &self.db,
            "DELETE FROM rate_limits WHERE window_started_at < ?",
            vec![now.saturating_sub(3_600).into()],
        )
        .await?;
        exec(
            &self.db,
            "DELETE FROM backchannel_tasks \
             WHERE delivered_at IS NOT NULL AND delivered_at < ?",
            vec![now.saturating_sub(7 * 86_400).into()],
        )
        .await?;
        Ok(())
    }
}
