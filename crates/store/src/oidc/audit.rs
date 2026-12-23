use super::*;

impl OidcStore {
    pub async fn append_audit(&self, now: i64, event: &AuditEventInput) -> anyhow::Result<()> {
        insert_audit_at(&self.db, now, event).await
    }

    pub async fn list_audit(&self, limit: usize) -> anyhow::Result<Vec<AuditEventRecord>> {
        let rows = all(
            &self.db,
            "SELECT id, occurred_at, issuer, actor_person_id, actor_client_id, action, \
             outcome, reason_code, correlation_id, target, metadata \
             FROM audit_events ORDER BY occurred_at DESC, id DESC LIMIT ?",
            vec![(limit.clamp(1, 1000) as i64).into()],
        )
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(AuditEventRecord {
                    id: row.try_get("", "id")?,
                    occurred_at: row.try_get("", "occurred_at")?,
                    issuer: row.try_get("", "issuer")?,
                    actor_person_id: row.try_get("", "actor_person_id")?,
                    actor_client_id: row.try_get("", "actor_client_id")?,
                    action: row.try_get("", "action")?,
                    outcome: row.try_get("", "outcome")?,
                    reason_code: row.try_get("", "reason_code")?,
                    correlation_id: row.try_get("", "correlation_id")?,
                    target: row.try_get("", "target")?,
                    metadata: row.try_get("", "metadata")?,
                })
            })
            .collect()
    }
}
