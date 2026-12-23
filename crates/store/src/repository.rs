use adscope_protocol::{DeletedUser, DirectoryBatch, Group, OrganizationalUnit, User, UserStatus};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, Database, DatabaseConnection, DbBackend, DbErr,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set, SqlErr, Statement,
    TransactionTrait,
};
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    entities,
    mapping::{domain_active_model, user_status_from_storage, user_status_to_storage},
    models::{
        CredentialCiphertextBatch, CredentialCiphertextEntry, CredentialRecord, DeleteOuOutcome,
        DomainPatch, DomainRecord, UserContactPatch, UserCreateInput, UserCredentialInput,
        UserDirectoryPatch, UserListFilter,
    },
    revision::{
        MAX_REVISION_ALLOCATION_ATTEMPTS, METADATA_KEY, SyncRevisionChannel,
        confirm_revision_update_sql, i64_to_u64_revision, load_metadata,
        try_allocate_credential_revision, try_allocate_directory_revision, u64_to_i64_revision,
    },
    sql::bind_placeholders,
};

#[derive(Clone)]
pub struct Repository {
    pub(crate) db: DatabaseConnection,
}

impl Repository {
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
        crate::schema::initialize_schema(&self.db).await?;
        self.ensure_metadata().await?;
        Ok(())
    }

    pub fn connection(&self) -> DatabaseConnection {
        self.db.clone()
    }

    pub(crate) async fn initialize_identity_schema_only(&self) -> anyhow::Result<()> {
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS sync_metadata (
    key TEXT PRIMARY KEY NOT NULL,
    directory_revision BIGINT NOT NULL CHECK (directory_revision >= 0),
    credential_revision BIGINT NOT NULL CHECK (credential_revision >= 0)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS organizational_units (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    parent_id TEXT NULL,
    changed_revision BIGINT NOT NULL CHECK (changed_revision >= 0)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS users (
    person_id TEXT PRIMARY KEY NOT NULL,
    username TEXT NOT NULL,
    display_name TEXT NOT NULL,
    surname TEXT NOT NULL DEFAULT '',
    given_name TEXT NOT NULL DEFAULT '',
    email TEXT NULL,
    mobile TEXT NULL,
    telephone TEXT NULL,
    organizational_unit_id TEXT NOT NULL,
    status TEXT NOT NULL,
    changed_revision BIGINT NOT NULL CHECK (changed_revision >= 0)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE UNIQUE INDEX IF NOT EXISTS users_username_unique ON users(username)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS deleted_users (
    person_id TEXT PRIMARY KEY NOT NULL,
    changed_revision BIGINT NOT NULL CHECK (changed_revision >= 0)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS groups (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    organizational_unit_id TEXT NOT NULL,
    member_person_ids TEXT NOT NULL,
    changed_revision BIGINT NOT NULL CHECK (changed_revision >= 0)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS user_credentials (
    person_id TEXT PRIMARY KEY NOT NULL,
    password_ciphertext TEXT NOT NULL,
    password_verifier TEXT NOT NULL,
    changed_revision BIGINT NOT NULL CHECK (changed_revision >= 0)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS person_security (
    person_id TEXT PRIMARY KEY NOT NULL,
    security_version BIGINT NOT NULL DEFAULT 1 CHECK (security_version >= 1)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS person_roles (
    person_id TEXT NOT NULL,
    role TEXT NOT NULL,
    scope_id TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (person_id, role, scope_id)
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS webauthn_credentials (
    credential_id TEXT PRIMARY KEY NOT NULL,
    person_id TEXT NOT NULL,
    name TEXT NOT NULL,
    public_key TEXT NOT NULL,
    sign_count BIGINT NOT NULL CHECK (sign_count >= 0),
    created_at BIGINT NOT NULL,
    last_used_at BIGINT NULL
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS webauthn_challenges (
    challenge_id TEXT PRIMARY KEY NOT NULL,
    person_id TEXT NOT NULL,
    issuer TEXT NOT NULL,
    purpose TEXT NOT NULL,
    challenge TEXT NOT NULL,
    expires_at BIGINT NOT NULL,
    used_at BIGINT NULL
)
"#,
            )
            .await?;
        self.db
            .execute_unprepared(
                r#"
CREATE TABLE IF NOT EXISTS domains (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    enabled BOOLEAN NOT NULL,
    mirror_root_dn TEXT NOT NULL,
    quarantine_ou_dn TEXT NOT NULL,
    upn_suffix TEXT NOT NULL,
    person_id_attribute TEXT NOT NULL,
    managed_group_id_attribute TEXT NOT NULL,
    connector_key_hash TEXT NOT NULL,
    applied_directory_revision BIGINT NOT NULL CHECK (applied_directory_revision >= 0),
    applied_credential_revision BIGINT NOT NULL CHECK (applied_credential_revision >= 0)
)
"#,
            )
            .await?;
        Ok(())
    }
}

pub(crate) async fn initialize_identity_schema(db: &DatabaseConnection) -> anyhow::Result<()> {
    Repository::from_connection(db.clone())
        .initialize_identity_schema_only()
        .await
}

mod credentials;
mod directory;
mod domains;
mod groups;
mod revisions;
mod users;

fn new_person_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

async fn person_id_is_deleted<C: ConnectionTrait>(
    connection: &C,
    backend: DbBackend,
    person_id: &str,
) -> anyhow::Result<bool> {
    let row = connection
        .query_one_raw(Statement::from_sql_and_values(
            backend,
            bind_placeholders(
                backend,
                "SELECT 1 AS present FROM deleted_users WHERE person_id = ?",
            ),
            [person_id.into()],
        ))
        .await?;
    Ok(row.is_some())
}

fn escape_ldap_dn_value(value: &str) -> String {
    let mut escaped = String::new();
    let mut chars = value.char_indices().peekable();

    while let Some((index, character)) = chars.next() {
        let is_first = index == 0;
        let is_last = chars.peek().is_none();
        if (is_first && (character == ' ' || character == '#'))
            || (is_last && character == ' ')
            || matches!(character, ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=')
        {
            escaped.push('\\');
        }
        escaped.push(character);
    }

    escaped
}
