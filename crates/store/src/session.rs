use sea_orm::{ConnectionTrait, Database, DatabaseConnection};

mod login_limits;
mod queries;
mod revocation;
mod rows;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub sid: String,
    pub token_hash: String,
    pub issuer: String,
    pub person_id: String,
    pub auth_time: i64,
    pub last_seen_at: i64,
    pub idle_expires_at: i64,
    pub absolute_expires_at: i64,
    pub security_version: u64,
    pub acr: String,
    pub amr: Vec<String>,
    pub csrf_token: String,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct NewAuditEvent {
    pub occurred_at: i64,
    pub issuer: Option<String>,
    pub actor_person_id: Option<String>,
    pub action: String,
    pub outcome: String,
    pub reason_code: Option<String>,
    pub target: Option<String>,
}

pub struct ReauthUpdate<'a> {
    pub sid: &'a str,
    pub expected_security_version: u64,
    pub auth_time: i64,
    pub acr: &'a str,
    pub amr: &'a [String],
    pub security_version: u64,
    pub csrf_token: &'a str,
    pub audit: &'a NewAuditEvent,
}

#[derive(Clone)]
pub struct SessionStore {
    db: DatabaseConnection,
}

impl SessionStore {
    pub async fn connect(database_url: &str) -> anyhow::Result<Self> {
        Ok(Self {
            db: Database::connect(database_url).await?,
        })
    }

    pub fn from_connection(db: DatabaseConnection) -> Self {
        Self { db }
    }

    pub async fn ping(&self) -> anyhow::Result<()> {
        self.db.execute_unprepared("SELECT 1").await?;
        Ok(())
    }

    pub async fn initialize_schema(&self) -> anyhow::Result<()> {
        crate::schema::initialize_schema(&self.db).await
    }
}

pub(crate) async fn initialize_session_schema(db: &DatabaseConnection) -> anyhow::Result<()> {
    db.execute_unprepared(
        r#"
CREATE TABLE IF NOT EXISTS sessions (
    sid TEXT PRIMARY KEY NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    issuer TEXT NOT NULL,
    person_id TEXT NOT NULL,
    auth_time BIGINT NOT NULL,
    last_seen_at BIGINT NOT NULL,
    idle_expires_at BIGINT NOT NULL,
    absolute_expires_at BIGINT NOT NULL,
    security_version BIGINT NOT NULL,
    acr TEXT NOT NULL,
    amr TEXT NOT NULL,
    csrf_token TEXT NOT NULL,
    revoked_at BIGINT NULL
)
"#,
    )
    .await?;
    db.execute_unprepared(
        r#"
CREATE TABLE IF NOT EXISTS login_limits (
    limit_key TEXT PRIMARY KEY NOT NULL,
    failed_count BIGINT NOT NULL,
    window_started_at BIGINT NOT NULL,
    locked_until BIGINT NOT NULL
)
"#,
    )
    .await?;
    Ok(())
}
