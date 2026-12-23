use adscope_protocol::{AdminRole, UserStatus};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DomainRecord {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub mirror_root_dn: String,
    pub quarantine_ou_dn: String,
    pub upn_suffix: String,
    pub person_id_attribute: String,
    pub managed_group_id_attribute: String,
    pub syncer_key_hash: String,
    pub applied_directory_revision: u64,
    pub applied_credential_revision: u64,
}

/// 域的人员身份属性默认值：未指定时使用，默认值只在这里定义。
pub const DEFAULT_PERSON_ID_ATTRIBUTE: &str = "extensionAttribute1";

/// 域的受管组标识属性默认值：未指定时使用，默认值只在这里定义。
pub const DEFAULT_MANAGED_GROUP_ID_ATTRIBUTE: &str = "adminDescription";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteOuOutcome {
    Deleted,
    NotFound,
    NotEmpty,
}

/// 未填写的域属性回落到默认值；空白字符串同样按未填写处理。
pub fn attribute_or_default(value: Option<String>, default: &str) -> String {
    match value.map(|value| value.trim().to_string()) {
        Some(value) if !value.is_empty() => value,
        _ => default.to_string(),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DomainPatch {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub mirror_root_dn: Option<String>,
    pub quarantine_ou_dn: Option<String>,
    pub upn_suffix: Option<String>,
    pub person_id_attribute: Option<String>,
    pub managed_group_id_attribute: Option<String>,
    pub syncer_key_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserDirectoryPatch {
    pub person_id: String,
    pub username: String,
    pub display_name: String,
    pub surname: String,
    pub given_name: String,
    pub email: Option<String>,
    pub mobile: Option<String>,
    pub telephone: Option<String>,
    pub organizational_unit_id: String,
    pub status: UserStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewUserDirectory {
    pub username: String,
    pub display_name: String,
    pub surname: String,
    pub given_name: String,
    pub email: Option<String>,
    pub mobile: Option<String>,
    pub telephone: Option<String>,
    pub organizational_unit_id: String,
    pub status: UserStatus,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserListFilter {
    pub person_id: Option<String>,
    pub username: Option<String>,
    pub organizational_unit_id: Option<String>,
    pub status: Option<UserStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserContactPatch {
    pub email: Option<String>,
    pub mobile: Option<String>,
    pub telephone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserCredentialInput {
    pub password_ciphertext: String,
    pub password_verifier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserCreateInput {
    pub directory: NewUserDirectory,
    pub credential: UserCredentialInput,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredentialRecord {
    pub person_id: String,
    pub password_ciphertext: String,
    pub password_verifier: String,
    pub changed_revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredentialCiphertextEntry {
    pub person_id: String,
    pub password_ciphertext: String,
    pub status: UserStatus,
    pub changed_revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredentialCiphertextBatch {
    pub server_revision: u64,
    pub batch_revision: u64,
    pub credentials: Vec<CredentialCiphertextEntry>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersonRoleRecord {
    pub person_id: String,
    pub role: AdminRole,
    pub scope_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebAuthnCredentialRecord {
    pub credential_id: String,
    pub person_id: String,
    pub name: String,
    pub public_key: String,
    pub sign_count: u64,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebAuthnCredentialSummary {
    pub credential_id: String,
    pub name: String,
    pub sign_count: u64,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebAuthnChallengeRecord {
    pub challenge_id: String,
    pub person_id: String,
    pub issuer: String,
    pub purpose: String,
    pub challenge: String,
    pub expires_at: i64,
    pub used_at: Option<i64>,
}
