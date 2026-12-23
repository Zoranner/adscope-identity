use adscope_issuer::constant_time_eq;
use sea_orm::{
    ConnectionTrait, Database, DatabaseConnection, QueryResult, TransactionTrait, sea_query::Value,
};

use crate::sql::{all, exec, one};

use sha2::{Digest, Sha256};

fn random_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn sha256_token(value: &str) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(value.as_bytes())))
}

fn userinfo_audience(issuer: &str) -> String {
    format!("{issuer}/oauth2/userinfo")
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ApplicationRecord {
    pub id: String,
    pub name: String,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct ClientRecord {
    pub id: String,
    pub issuer: String,
    pub application_id: Option<String>,
    pub client_id: String,
    pub name: String,
    pub client_type: String,
    pub redirect_uris: Vec<String>,
    pub post_logout_redirect_uris: Vec<String>,
    pub backchannel_logout_uri: Option<String>,
    pub allowed_scopes: Vec<String>,
    pub allowed_resources: Vec<String>,
    pub allowed_groups: Vec<String>,
    pub allow_refresh: bool,
    pub can_introspect: bool,
    pub trust_level: String,
    pub trust_version: u64,
    pub enabled: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl ClientRecord {
    pub fn is_confidential(&self) -> bool {
        self.client_type == "confidential"
    }

    pub fn is_trusted(&self) -> bool {
        self.trust_level == "trusted"
    }
}

#[derive(Debug, Clone)]
pub struct ConsentRecord {
    pub issuer: String,
    pub person_id: String,
    pub client_id: String,
    pub scopes: Vec<String>,
    pub trust_version: u64,
    pub granted_at: i64,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct AuthRequestRecord {
    pub request_id: String,
    pub issuer: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub state: String,
    pub nonce: Option<String>,
    pub code_challenge: String,
    pub resource: String,
    pub prompt: Option<String>,
    pub max_age: Option<i64>,
    pub acr_values: Option<String>,
    pub session_sid: String,
    pub person_id: String,
    pub csrf_token: String,
    pub expires_at: i64,
    pub used_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct AuthorizationCodeRecord {
    pub code_hash: String,
    pub issuer: String,
    pub client_id: String,
    pub person_id: String,
    pub session_sid: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub nonce: Option<String>,
    pub code_challenge: String,
    pub resource: String,
    pub auth_time: i64,
    pub acr: String,
    pub amr: Vec<String>,
    pub security_version: u64,
    pub expires_at: i64,
    pub used_at: Option<i64>,
    pub created_at: i64,
}

pub enum CodeExchangeOutcome {
    Completed,
    Replayed,
    Invalid,
}

pub enum RefreshExchangeOutcome {
    Rotated,
    Reused,
    Invalid,
}

#[derive(Debug, Clone)]
pub struct GrantRecord {
    pub grant_id: String,
    pub issuer: String,
    pub client_id: String,
    pub person_id: String,
    pub session_sid: String,
    pub scopes: Vec<String>,
    pub resource: String,
    pub security_version: u64,
    pub source_code_hash: Option<String>,
    pub auth_time: i64,
    pub acr: String,
    pub amr: Vec<String>,
    pub nonce: Option<String>,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct RefreshTokenRecord {
    pub token_hash: String,
    pub grant_id: String,
    pub issuer: String,
    pub client_id: String,
    pub state: String,
    pub issued_at: i64,
    pub idle_expires_at: i64,
    pub absolute_expires_at: i64,
    pub used_at: Option<i64>,
    pub replaced_by: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AccessTokenRecord {
    pub jti: String,
    pub grant_id: String,
    pub issuer: String,
    pub client_id: String,
    pub person_id: String,
    pub scope: String,
    pub audience: String,
    pub issued_at: i64,
    pub expires_at: i64,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SigningKeyRecord {
    pub issuer: String,
    pub kid: String,
    pub state: String,
    pub public_jwk: String,
    pub private_key_ciphertext: String,
    pub root_key_id: String,
    pub created_at: i64,
    pub activated_at: Option<i64>,
    pub retired_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct BackchannelTaskRecord {
    pub id: String,
    pub issuer: String,
    pub client_id: String,
    pub sid: String,
    pub person_id: String,
    pub logout_token: String,
    pub uri: String,
    pub attempts: u64,
    pub next_attempt_at: i64,
    pub delivered_at: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuditEventInput {
    pub issuer: Option<String>,
    pub actor_person_id: Option<String>,
    pub actor_client_id: Option<String>,
    pub action: String,
    pub outcome: String,
    pub reason_code: Option<String>,
    pub correlation_id: Option<String>,
    pub target: Option<String>,
    pub metadata: Option<String>,
}

pub struct CodeExchangeCommand<'a> {
    pub code_hash: &'a str,
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub now: i64,
    pub grant: &'a GrantRecord,
    pub access: &'a AccessTokenRecord,
    pub refresh: Option<&'a RefreshTokenRecord>,
    pub audit: &'a AuditEventInput,
}

pub struct RefreshExchangeCommand<'a> {
    pub old_hash: &'a str,
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub now: i64,
    pub new_refresh: &'a RefreshTokenRecord,
    pub access: &'a AccessTokenRecord,
    pub audit: &'a AuditEventInput,
    pub reuse_audit: &'a AuditEventInput,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AuditEventRecord {
    pub id: String,
    pub occurred_at: i64,
    pub issuer: Option<String>,
    pub actor_person_id: Option<String>,
    pub actor_client_id: Option<String>,
    pub action: String,
    pub outcome: String,
    pub reason_code: Option<String>,
    pub correlation_id: Option<String>,
    pub target: Option<String>,
    pub metadata: Option<String>,
}

#[derive(Clone)]
pub struct OidcStore {
    pub db: DatabaseConnection,
}

impl OidcStore {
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

mod audit;
mod authorizations;
mod backchannel;
mod clients;
pub(crate) mod grants;
mod keys;
mod maintenance;
mod rows;
pub(crate) mod schema;

pub use rows::client_allows_resource;
use rows::{
    CLIENT_SELECT, KEY_SELECT, insert_access_row, insert_audit, insert_audit_at, insert_code_row,
    insert_grant_row, insert_refresh_row, row_to_auth_request, row_to_client, row_to_code,
    row_to_grant, row_to_key, row_to_refresh,
};
