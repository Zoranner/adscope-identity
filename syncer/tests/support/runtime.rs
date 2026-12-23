use adscope_protocol::*;
use adscope_syncer::*;
use async_trait::async_trait;
use std::sync::{Arc, Mutex};

pub struct RecordingControlPlane {
    pub sync_response: Arc<SyncerSyncResponse>,
    pub confirms: Arc<Mutex<Vec<SyncerConfirmRequest>>>,
    pub fail_confirm_channel: Option<SyncChannel>,
    pub reject_confirm_channel: Option<SyncChannel>,
    pub expected_sync_request: ExpectedSyncRequest,
}

impl RecordingControlPlane {
    pub fn with_directory_batch(directory: DirectoryBatch) -> Self {
        Self::with_batches(directory, empty_credential_batch())
    }

    pub fn with_batches(directory: DirectoryBatch, credentials: CredentialBatch) -> Self {
        Self {
            sync_response: Arc::new(SyncerSyncResponse {
                directory,
                credentials,
                directory_config: DomainDirectoryConfig::example(),
            }),
            confirms: Arc::new(Mutex::new(Vec::new())),
            fail_confirm_channel: None,
            reject_confirm_channel: None,
            expected_sync_request: ExpectedSyncRequest::default(),
        }
    }

    pub fn with_confirm_failure(mut self, channel: SyncChannel) -> Self {
        self.fail_confirm_channel = Some(channel);
        self
    }

    pub fn with_confirm_rejection(mut self, channel: SyncChannel) -> Self {
        self.reject_confirm_channel = Some(channel);
        self
    }

    pub fn with_expected_sync_request(
        mut self,
        expected_sync_request: ExpectedSyncRequest,
    ) -> Self {
        self.expected_sync_request = expected_sync_request;
        self
    }

    pub fn confirmed_directory_revision(&self) -> Option<u64> {
        self.confirmed_revision(SyncChannel::Directory)
    }

    pub fn confirmed_credential_revision(&self) -> Option<u64> {
        self.confirmed_revision(SyncChannel::Credential)
    }

    pub fn confirmed_revision(&self, channel: SyncChannel) -> Option<u64> {
        self.confirms
            .lock()
            .unwrap()
            .iter()
            .find(|confirm| confirm.channel == channel && confirm.success)
            .map(|confirm| confirm.target_revision)
    }

    pub fn failed_confirm_error_code(&self, channel: SyncChannel) -> Option<String> {
        self.confirms
            .lock()
            .unwrap()
            .iter()
            .find(|confirm| confirm.channel == channel && !confirm.success)
            .and_then(|confirm| confirm.error_code.clone())
    }
}

#[async_trait]
impl ControlPlaneClient for RecordingControlPlane {
    async fn sync(&self, request: SyncerSyncRequest) -> anyhow::Result<SyncerSyncResponse> {
        assert_eq!(request.domain_id, "domain-a");
        assert_eq!(
            request.applied_directory_revision,
            self.expected_sync_request.applied_directory_revision
        );
        assert_eq!(
            request.applied_credential_revision,
            self.expected_sync_request.applied_credential_revision
        );
        assert_eq!(
            request.rebuild_directory,
            self.expected_sync_request.rebuild_directory
        );
        assert_eq!(
            request.rebuild_credentials,
            self.expected_sync_request.rebuild_credentials
        );

        Ok((*self.sync_response).clone())
    }

    async fn confirm(
        &self,
        request: SyncerConfirmRequest,
    ) -> anyhow::Result<SyncerConfirmResponse> {
        self.confirms.lock().unwrap().push(request.clone());
        if self.fail_confirm_channel == Some(request.channel) {
            anyhow::bail!("confirm failed");
        }

        Ok(SyncerConfirmResponse {
            accepted: self.reject_confirm_channel != Some(request.channel),
        })
    }
}

#[derive(Clone, Copy, Default)]
pub struct ExpectedSyncRequest {
    pub applied_directory_revision: u64,
    pub applied_credential_revision: u64,
    pub rebuild_directory: bool,
    pub rebuild_credentials: bool,
}

#[derive(Clone)]
pub struct RecordingDirectory {
    pub fail_directory_kind: Option<&'static str>,
    pub fail_password_person_id: Option<&'static str>,
    pub fail_open: bool,
    pub opened_batches: Arc<Mutex<u32>>,
}

impl RecordingDirectory {
    pub fn succeeds() -> Self {
        Self {
            fail_directory_kind: None,
            fail_password_person_id: None,
            fail_open: false,
            opened_batches: Arc::new(Mutex::new(0)),
        }
    }

    pub fn fails_directory(kind: &'static str) -> Self {
        Self {
            fail_directory_kind: Some(kind),
            fail_password_person_id: None,
            fail_open: false,
            opened_batches: Arc::new(Mutex::new(0)),
        }
    }

    pub fn fails_password_for(person_id: &'static str) -> Self {
        Self {
            fail_directory_kind: None,
            fail_password_person_id: Some(person_id),
            fail_open: false,
            opened_batches: Arc::new(Mutex::new(0)),
        }
    }

    pub fn fails_to_open() -> Self {
        Self {
            fail_directory_kind: None,
            fail_password_person_id: None,
            fail_open: true,
            opened_batches: Arc::new(Mutex::new(0)),
        }
    }
}

#[async_trait]
impl DirectoryClient for RecordingDirectory {
    type Batch = RecordingDirectoryBatch;

    async fn open_batch(&self) -> anyhow::Result<Self::Batch> {
        *self.opened_batches.lock().unwrap() += 1;
        if self.fail_open {
            anyhow::bail!("GSS-API bind failed");
        }
        Ok(RecordingDirectoryBatch(self.clone()))
    }
}

pub struct RecordingDirectoryBatch(RecordingDirectory);

#[async_trait]
impl DirectoryBatchSession for RecordingDirectoryBatch {
    async fn apply(
        &mut self,
        operation: &DirectoryOperation,
        _context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        if self.0.fail_directory_kind == Some(directory_kind_name(operation.kind)) {
            anyhow::bail!("directory operation failed");
        }

        Ok(())
    }

    async fn set_password(
        &mut self,
        credential: &CredentialEntry,
        _context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        if self.0.fail_password_person_id == Some(credential.person_id.as_str()) {
            anyhow::bail!("password failed");
        }

        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct MemoryLocalState {
    pub state: Arc<Mutex<LocalRevisionState>>,
    pub save_count: Arc<Mutex<u32>>,
}

impl MemoryLocalState {
    pub fn save_count(&self) -> u32 {
        *self.save_count.lock().unwrap()
    }
}

impl LocalStateStore for MemoryLocalState {
    fn load(&self) -> anyhow::Result<LocalRevisionState> {
        Ok(*self.state.lock().unwrap())
    }

    fn save(&self, state: LocalRevisionState) -> anyhow::Result<()> {
        *self.state.lock().unwrap() = state;
        *self.save_count.lock().unwrap() += 1;
        Ok(())
    }
}

pub fn directory_batch(batch_revision: u64) -> DirectoryBatch {
    DirectoryBatch {
        server_revision: batch_revision,
        batch_revision,
        organizational_units: vec![OrganizationalUnit {
            id: "ou-rd".to_string(),
            name: "Research".to_string(),
            parent_id: None,
            changed_revision: batch_revision,
        }],
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: vec![User {
            person_id: "person-1001".to_string(),
            username: "zhangsan".to_string(),
            display_name: "Zhang San".to_string(),
            surname: "Zhang".to_string(),
            given_name: "San".to_string(),
            email: Some("zhangsan@example.com".to_string()),
            mobile: None,
            telephone: None,
            organizational_unit_id: "ou-rd".to_string(),
            status: UserStatus::Active,
            changed_revision: batch_revision,
        }],
        groups: vec![Group {
            id: "developers".to_string(),
            name: "Developers".to_string(),
            organizational_unit_id: "ou-rd".to_string(),
            member_person_ids: vec!["person-1001".to_string()],
            changed_revision: batch_revision,
        }],
        deleted_users: Vec::new(),
        has_more: false,
    }
}

pub fn invalid_directory_batch(batch_revision: u64) -> DirectoryBatch {
    DirectoryBatch {
        server_revision: batch_revision,
        batch_revision,
        organizational_units: vec![
            OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "Research".to_string(),
                parent_id: None,
                changed_revision: batch_revision,
            },
            OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "Duplicate Research".to_string(),
                parent_id: None,
                changed_revision: batch_revision,
            },
        ],
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: false,
    }
}

pub fn credential_batch(batch_revision: u64) -> CredentialBatch {
    CredentialBatch {
        server_revision: batch_revision,
        batch_revision,
        credentials: vec![CredentialEntry {
            person_id: "person-1001".to_string(),
            plaintext_password: "NewPass123!".to_string(),
            status: UserStatus::Active,
            changed_revision: batch_revision,
        }],
        has_more: false,
    }
}

pub fn empty_directory_batch() -> DirectoryBatch {
    DirectoryBatch {
        server_revision: 0,
        batch_revision: 0,
        organizational_units: Vec::new(),
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: false,
    }
}

pub fn empty_credential_batch() -> CredentialBatch {
    CredentialBatch {
        server_revision: 0,
        batch_revision: 0,
        credentials: Vec::new(),
        has_more: false,
    }
}

pub fn directory_kind_name(kind: adscope_protocol::DirectoryOperationKind) -> &'static str {
    match kind {
        adscope_protocol::DirectoryOperationKind::EnsureOu => "ensure_ou",
        adscope_protocol::DirectoryOperationKind::EnsureUser => "ensure_user",
        adscope_protocol::DirectoryOperationKind::EnsureUserPlacement => "ensure_user_placement",
        adscope_protocol::DirectoryOperationKind::EnsureGroup => "ensure_group",
        adscope_protocol::DirectoryOperationKind::EnsureGroupMembers => "ensure_group_members",
        adscope_protocol::DirectoryOperationKind::DisableUser => "disable_user",
        adscope_protocol::DirectoryOperationKind::MoveUserToQuarantine => "move_user_to_quarantine",
        adscope_protocol::DirectoryOperationKind::RetireUser => "retire_user",
    }
}

pub fn temp_state_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "adscope-syncer-{name}-{}-{}.json",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ))
}
