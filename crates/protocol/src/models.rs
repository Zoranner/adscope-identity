use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrganizationalUnit {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub changed_revision: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UserStatus {
    Active,
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct User {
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
    pub changed_revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeletedUser {
    pub person_id: String,
    pub changed_revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub organizational_unit_id: String,
    pub member_person_ids: Vec<String>,
    pub changed_revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DomainDirectoryConfig {
    pub domain_id: String,
    pub mirror_root_dn: String,
    pub quarantine_ou_dn: String,
    pub upn_suffix: String,
    pub person_id_attribute: String,
    pub managed_group_id_attribute: String,
}

impl DomainDirectoryConfig {
    pub fn example() -> Self {
        Self {
            domain_id: "domain-a".to_string(),
            mirror_root_dn: "OU=Mirror,DC=example,DC=com".to_string(),
            quarantine_ou_dn: "OU=Quarantine,DC=example,DC=com".to_string(),
            upn_suffix: "example.com".to_string(),
            person_id_attribute: "extensionAttribute1".to_string(),
            managed_group_id_attribute: "adminDescription".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DirectoryBatch {
    pub server_revision: u64,
    pub batch_revision: u64,
    pub organizational_units: Vec<OrganizationalUnit>,
    pub organizational_unit_dns: BTreeMap<String, String>,
    pub users: Vec<User>,
    pub groups: Vec<Group>,
    #[serde(default)]
    pub deleted_users: Vec<DeletedUser>,
    pub has_more: bool,
}

impl DirectoryBatch {
    pub fn confirm_revision(&self) -> u64 {
        self.batch_revision
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredentialEntry {
    pub person_id: String,
    pub plaintext_password: String,
    pub status: UserStatus,
    pub changed_revision: u64,
}

impl fmt::Debug for CredentialEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CredentialEntry")
            .field("person_id", &self.person_id)
            .field("plaintext_password", &"[redacted]")
            .field("status", &self.status)
            .field("changed_revision", &self.changed_revision)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredentialBatch {
    pub server_revision: u64,
    pub batch_revision: u64,
    pub credentials: Vec<CredentialEntry>,
    pub has_more: bool,
}

impl CredentialBatch {
    pub fn confirm_revision(&self) -> u64 {
        self.batch_revision
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncChannel {
    Directory,
    Credential,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SyncSummary {
    pub succeeded: u32,
    pub failed: u32,
    pub skipped: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncerSyncRequest {
    pub domain_id: String,
    pub applied_directory_revision: u64,
    pub applied_credential_revision: u64,
    pub rebuild_directory: bool,
    pub rebuild_credentials: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncerSyncResponse {
    pub directory: DirectoryBatch,
    pub credentials: CredentialBatch,
    pub directory_config: DomainDirectoryConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncerConfirmRequest {
    pub domain_id: String,
    pub channel: SyncChannel,
    /// Maximum revision fully applied for this batch, not the server's latest revision.
    pub target_revision: u64,
    pub success: bool,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncerConfirmResponse {
    pub accepted: bool,
}
