use adscope_protocol::SyncChannel;
use adscope_syncer::{FileLocalStateStore, LocalRevisionState, LocalStateStore, SyncerRuntime};
use std::{fs, sync::Arc};

#[path = "support/mod.rs"]
mod support;

use support::runtime::*;

#[tokio::test]
async fn runtime_confirms_directory_only_after_full_success() {
    let control = RecordingControlPlane::with_directory_batch(directory_batch(5));
    let directory = RecordingDirectory::succeeds();
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a".to_string(), control, directory, state);

    let summary = runtime.run_once().await.unwrap();

    assert_eq!(
        runtime.local_state(),
        LocalRevisionState {
            applied_directory_revision: 5,
            applied_credential_revision: 0,
        }
    );
    assert_eq!(
        runtime.control_plane().confirmed_directory_revision(),
        Some(5)
    );
    assert!(summary.directory_failure.is_none());
    assert_eq!(
        runtime.control_plane().confirmed_credential_revision(),
        None
    );
}

#[tokio::test]
async fn runtime_confirms_a_successful_directory_page_at_its_batch_revision() {
    let mut batch = directory_batch(5);
    batch.server_revision = 7;
    batch.has_more = true;
    let control = RecordingControlPlane::with_directory_batch(batch);
    let directory = RecordingDirectory::succeeds();
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a", control, directory, state);

    runtime.run_once().await.unwrap();

    assert_eq!(runtime.local_state().applied_directory_revision, 5);
    assert_eq!(
        runtime.control_plane().confirmed_directory_revision(),
        Some(5)
    );
}

#[tokio::test]
async fn runtime_does_not_confirm_failed_directory_batch() {
    let control = RecordingControlPlane::with_directory_batch(directory_batch(5));
    let directory = RecordingDirectory::fails_directory("ensure_user");
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a".to_string(), control, directory, state);

    let summary = runtime.run_once().await.unwrap();

    assert_eq!(runtime.local_state().applied_directory_revision, 0);
    assert_eq!(runtime.control_plane().confirmed_directory_revision(), None);
    assert_eq!(
        runtime
            .control_plane()
            .failed_confirm_error_code(SyncChannel::Directory),
        Some("directory_execution_failed".to_string())
    );
    let failure = summary.directory_failure.unwrap();
    assert_eq!(failure.operation, "ensure_user");
    assert_eq!(failure.subject, "person-1001");
    assert!(failure.detail.contains("directory operation failed"));
}

#[tokio::test]
async fn session_open_failure_confirms_directory_without_advancing_revision() {
    let control = RecordingControlPlane::with_directory_batch(directory_batch(5));
    let directory = RecordingDirectory::fails_to_open();
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a", control, directory, state);

    let summary = runtime.run_once().await.unwrap();

    assert_eq!(runtime.local_state().applied_directory_revision, 0);
    assert_eq!(
        runtime
            .control_plane()
            .failed_confirm_error_code(SyncChannel::Directory),
        Some("directory_execution_failed".to_string())
    );
    assert_eq!(
        summary.directory_failure.unwrap().operation,
        "open_directory_batch"
    );
}

#[tokio::test]
async fn empty_batches_do_not_open_directory_sessions() {
    let control =
        RecordingControlPlane::with_batches(empty_directory_batch(), empty_credential_batch());
    let directory = RecordingDirectory::succeeds();
    let opened_batches = Arc::clone(&directory.opened_batches);
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a", control, directory, state);

    runtime.run_once().await.unwrap();

    assert_eq!(*opened_batches.lock().unwrap(), 0);
}

#[tokio::test]
async fn credential_failure_does_not_block_directory_confirmation() {
    let control = RecordingControlPlane::with_batches(directory_batch(5), credential_batch(2));
    let directory = RecordingDirectory::fails_password_for("person-1001");
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a".to_string(), control, directory, state);

    let summary = runtime.run_once().await.unwrap();

    assert_eq!(runtime.local_state().applied_directory_revision, 5);
    assert_eq!(runtime.local_state().applied_credential_revision, 0);
    assert_eq!(
        runtime.control_plane().confirmed_directory_revision(),
        Some(5)
    );
    assert_eq!(
        runtime.control_plane().confirmed_credential_revision(),
        None
    );
    assert_eq!(
        runtime
            .control_plane()
            .failed_confirm_error_code(SyncChannel::Credential),
        Some("credential_execution_failed".to_string())
    );
    let failure = summary.credential_failure.unwrap();
    assert_eq!(failure.operation, "set_password");
    assert_eq!(failure.subject, "person-1001");
    assert!(failure.detail.contains("password failed"));
    assert!(!failure.detail.contains("NewPass123!"));
}

#[tokio::test]
async fn confirm_failure_does_not_advance_local_revision() {
    let control = RecordingControlPlane::with_directory_batch(directory_batch(5))
        .with_confirm_failure(SyncChannel::Directory);
    let directory = RecordingDirectory::succeeds();
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a".to_string(), control, directory, state);

    assert!(runtime.run_once().await.is_err());

    assert_eq!(runtime.local_state().applied_directory_revision, 0);
    assert_eq!(
        runtime.control_plane().confirmed_directory_revision(),
        Some(5)
    );
}

#[tokio::test]
async fn invalid_file_state_rebuilds_both_channels_and_overwrites_after_confirm() {
    let path = temp_state_path("rebuild-invalid-json");
    fs::write(&path, "not-json").unwrap();
    let control = RecordingControlPlane::with_batches(directory_batch(5), credential_batch(2))
        .with_expected_sync_request(ExpectedSyncRequest {
            applied_directory_revision: 0,
            applied_credential_revision: 0,
            rebuild_directory: true,
            rebuild_credentials: true,
        });
    let directory = RecordingDirectory::succeeds();
    let state = FileLocalStateStore::new(&path);
    let mut runtime = SyncerRuntime::new("domain-a".to_string(), control, directory, state);

    runtime.run_once().await.unwrap();

    assert_eq!(
        runtime.local_state(),
        LocalRevisionState {
            applied_directory_revision: 5,
            applied_credential_revision: 2,
        }
    );

    let _ = fs::remove_file(path);
}

#[tokio::test]
async fn accepted_false_does_not_advance_local_revision() {
    let control = RecordingControlPlane::with_directory_batch(directory_batch(5))
        .with_confirm_rejection(SyncChannel::Directory);
    let directory = RecordingDirectory::succeeds();
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a".to_string(), control, directory, state);

    runtime.run_once().await.unwrap();

    assert_eq!(runtime.local_state().applied_directory_revision, 0);
    assert_eq!(runtime.local_state_store().save_count(), 0);
    assert_eq!(
        runtime.control_plane().confirmed_directory_revision(),
        Some(5)
    );
}

#[tokio::test]
async fn directory_plan_error_sends_failed_directory_confirm() {
    let control = RecordingControlPlane::with_directory_batch(invalid_directory_batch(5));
    let directory = RecordingDirectory::succeeds();
    let state = MemoryLocalState::default();
    let mut runtime = SyncerRuntime::new("domain-a".to_string(), control, directory, state);

    runtime.run_once().await.unwrap();

    assert_eq!(runtime.local_state().applied_directory_revision, 0);
    assert_eq!(
        runtime
            .control_plane()
            .failed_confirm_error_code(SyncChannel::Directory),
        Some("directory_plan_failed".to_string())
    );
}

#[test]
fn file_local_state_store_round_trips_revisions() {
    let path = temp_state_path("round-trip");
    let store = FileLocalStateStore::new(&path);

    store
        .save(LocalRevisionState {
            applied_directory_revision: 8,
            applied_credential_revision: 13,
        })
        .unwrap();

    assert_eq!(
        store.load().unwrap(),
        LocalRevisionState {
            applied_directory_revision: 8,
            applied_credential_revision: 13,
        }
    );

    let _ = fs::remove_file(path);
}

#[test]
fn file_local_state_store_rejects_invalid_json() {
    let path = temp_state_path("invalid-json");
    fs::write(&path, "not-json").unwrap();
    let store = FileLocalStateStore::new(&path);

    assert!(store.load().is_err());

    let _ = fs::remove_file(path);
}
