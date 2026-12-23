use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserLoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdminRole {
    DirectoryAdmin,
    IdentityPlatformAdmin,
    ApplicationAdmin,
}

impl AdminRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectoryAdmin => "directory_admin",
            Self::IdentityPlatformAdmin => "identity_platform_admin",
            Self::ApplicationAdmin => "application_admin",
        }
    }
}

impl std::fmt::Display for AdminRole {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for AdminRole {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "directory_admin" => Ok(Self::DirectoryAdmin),
            "identity_platform_admin" => Ok(Self::IdentityPlatformAdmin),
            "application_admin" => Ok(Self::ApplicationAdmin),
            _ => Err(format!("unsupported admin role: {value}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersonSecuritySnapshot {
    pub person_id: String,
    pub exists: bool,
    pub active: bool,
    pub security_version: u64,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub mobile: Option<String>,
    pub telephone: Option<String>,
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionContext {
    pub sid: String,
    pub issuer: String,
    pub person_id: String,
    pub auth_time: u64,
    pub acr: String,
    pub amr: Vec<String>,
    pub security_version: u64,
    pub csrf_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PasswordVerificationResult {
    pub authenticated: bool,
    pub snapshot: Option<PersonSecuritySnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersonPasswordVerificationRequest {
    pub person_id: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AdminAuthorizationRequest {
    pub person_id: String,
    pub role: AdminRole,
    #[serde(default)]
    pub scope_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AdminAuthorizationResponse {
    pub allowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PasswordChangeRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PasswordChangeResponse {
    pub person_id: String,
    pub credential_revision: u64,
}
