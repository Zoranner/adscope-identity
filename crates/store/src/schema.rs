use sea_orm::{ConnectionTrait, DatabaseConnection};

const AUDIT_EVENTS_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS audit_events (
    id TEXT PRIMARY KEY NOT NULL,
    occurred_at BIGINT NOT NULL,
    issuer TEXT NULL,
    actor_person_id TEXT NULL,
    actor_client_id TEXT NULL,
    action TEXT NOT NULL,
    outcome TEXT NOT NULL,
    reason_code TEXT NULL,
    correlation_id TEXT NULL,
    target TEXT NULL,
    metadata TEXT NULL
)
"#;

pub async fn initialize_schema(db: &DatabaseConnection) -> anyhow::Result<()> {
    crate::repository::initialize_identity_schema(db).await?;
    crate::session::initialize_session_schema(db).await?;
    crate::oidc::schema::initialize(db).await?;
    db.execute_unprepared(AUDIT_EVENTS_SCHEMA).await?;
    Ok(())
}
