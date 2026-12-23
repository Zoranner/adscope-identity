use adscope_protocol::*;
use adscope_store::*;
use sea_orm::{ConnectionTrait, Database};
use std::collections::BTreeMap;

#[path = "support/repository.rs"]
mod support;

use support::*;

#[tokio::test]
async fn repository_pages_directory_revisions_and_limits_ou_context_to_the_batch() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            vec![
                OrganizationalUnit {
                    id: "ou-root".to_string(),
                    name: "Root".to_string(),
                    parent_id: None,
                    changed_revision: 0,
                },
                OrganizationalUnit {
                    id: "ou-unused".to_string(),
                    name: "Unused".to_string(),
                    parent_id: None,
                    changed_revision: 0,
                },
                OrganizationalUnit {
                    id: "ou-child".to_string(),
                    name: "Child".to_string(),
                    parent_id: Some("ou-root".to_string()),
                    changed_revision: 0,
                },
            ],
            vec![UserDirectoryPatch {
                organizational_unit_id: "ou-root".to_string(),
                ..user_patch("1001", "zhangsan@example.com")
            }],
            Vec::new(),
        )
        .await
        .unwrap();
    repository
        .upsert_directory(
            Vec::new(),
            vec![UserDirectoryPatch {
                organizational_unit_id: "ou-root".to_string(),
                ..user_patch("1002", "lisi@example.com")
            }],
            Vec::new(),
        )
        .await
        .unwrap();
    repository
        .upsert_directory(
            vec![OrganizationalUnit {
                id: "ou-child".to_string(),
                name: "Child".to_string(),
                parent_id: Some("ou-root".to_string()),
                changed_revision: 0,
            }],
            vec![UserDirectoryPatch {
                organizational_unit_id: "ou-child".to_string(),
                ..user_patch("1003", "wangwu@example.com")
            }],
            Vec::new(),
        )
        .await
        .unwrap();

    let first_batch = repository
        .list_directory_changed_after("domain-a", 0, false, 2)
        .await
        .unwrap();

    assert_eq!(first_batch.server_revision, 3);
    assert_eq!(first_batch.batch_revision, 2);
    assert!(first_batch.has_more);
    assert_eq!(
        first_batch
            .users
            .iter()
            .map(|user| user.person_id.as_str())
            .collect::<Vec<_>>(),
        vec!["1001", "1002"]
    );

    repository
        .confirm_directory_revision("domain-a", first_batch.batch_revision)
        .await
        .unwrap();
    let second_batch = repository
        .list_directory_changed_after("domain-a", first_batch.batch_revision, false, 2)
        .await
        .unwrap();

    assert_eq!(second_batch.server_revision, 3);
    assert_eq!(second_batch.batch_revision, 3);
    assert!(!second_batch.has_more);
    assert_eq!(
        second_batch
            .organizational_units
            .iter()
            .map(|ou| ou.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ou-child"]
    );
    assert_eq!(
        second_batch
            .users
            .iter()
            .map(|user| user.person_id.as_str())
            .collect::<Vec<_>>(),
        vec!["1003"]
    );
    assert_eq!(
        second_batch.organizational_unit_dns,
        BTreeMap::from([
            (
                "ou-child".to_string(),
                "OU=Child,OU=Root,OU=Mirror,DC=a,DC=example,DC=com".to_string(),
            ),
            (
                "ou-root".to_string(),
                "OU=Root,OU=Mirror,DC=a,DC=example,DC=com".to_string(),
            ),
        ])
    );
    assert!(
        !second_batch
            .organizational_unit_dns
            .contains_key("ou-unused")
    );
}

#[tokio::test]
async fn repository_allocates_continuous_revisions_for_repeated_writes() {
    let repository = sqlite_repository().await;

    let first_directory = repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch("1001", "first@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();
    let second_directory = repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch("1002", "second@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();
    let first_credential = repository
        .change_user_password(
            "1001",
            UserCredentialInput {
                password_ciphertext: "cipher:first".to_string(),
                password_verifier: "verify:first".to_string(),
            },
        )
        .await
        .unwrap();
    let second_credential = repository
        .change_user_password(
            "1002",
            UserCredentialInput {
                password_ciphertext: "cipher:second".to_string(),
                password_verifier: "verify:second".to_string(),
            },
        )
        .await
        .unwrap();

    assert_eq!((first_directory, second_directory), (1, 2));
    assert_eq!((first_credential, second_credential), (1, 2));
}

#[tokio::test]
async fn repository_updates_domain_revision_only_on_confirmed_channel() {
    let repository = sqlite_repository().await;

    for index in 1..=7 {
        repository
            .upsert_directory(
                Vec::new(),
                vec![user_patch(
                    &format!("directory-{index}"),
                    &format!("directory-{index}@example.com"),
                )],
                Vec::new(),
            )
            .await
            .unwrap();
    }
    for index in 1..=3 {
        repository
            .change_user_password(
                &format!("credential-{index}"),
                UserCredentialInput {
                    password_ciphertext: format!("cipher:{index}"),
                    password_verifier: format!("verify:{index}"),
                },
            )
            .await
            .unwrap();
    }

    repository
        .confirm_directory_revision("domain-a", 7)
        .await
        .unwrap();
    repository
        .confirm_credential_revision("domain-a", 3)
        .await
        .unwrap();
    assert!(
        repository
            .confirm_directory_revision("domain-a", 6)
            .await
            .is_err()
    );
    let domain = repository.get_domain("domain-a").await.unwrap().unwrap();

    assert_eq!(domain.applied_directory_revision, 7);
    assert_eq!(domain.applied_credential_revision, 3);
}

#[tokio::test]
async fn repository_preserves_both_channels_after_concurrent_confirmations() {
    let (database_url, database_path) =
        sqlite_file_database_url("concurrent_channel_confirmations");
    let repository = sqlite_file_repository(&database_url).await;

    seed_directory_revisions(&repository, 7).await;
    seed_credential_revisions(&repository, 3).await;

    let directory_repository = Repository::connect(&database_url).await.unwrap();
    let credential_repository = Repository::connect(&database_url).await.unwrap();
    let (directory_result, credential_result) = tokio::join!(
        directory_repository.confirm_directory_revision("domain-a", 7),
        credential_repository.confirm_credential_revision("domain-a", 3)
    );

    directory_result.unwrap();
    credential_result.unwrap();
    let domain = repository.get_domain("domain-a").await.unwrap().unwrap();

    assert_eq!(domain.applied_directory_revision, 7);
    assert_eq!(domain.applied_credential_revision, 3);

    drop(repository);
    drop(directory_repository);
    drop(credential_repository);
    let _ = std::fs::remove_file(database_path);
}

#[tokio::test]
async fn repository_domain_update_does_not_replace_row_and_preserves_both_confirmed_revisions() {
    let (database_url, database_path) = sqlite_file_database_url("domain_update_in_place");
    let repository = sqlite_file_repository(&database_url).await;
    seed_directory_revisions(&repository, 7).await;
    seed_credential_revisions(&repository, 3).await;
    repository
        .confirm_directory_revision("domain-a", 7)
        .await
        .unwrap();
    repository
        .confirm_credential_revision("domain-a", 3)
        .await
        .unwrap();

    let guard_connection = Database::connect(&database_url).await.unwrap();
    guard_connection
        .execute_unprepared(
            "CREATE TRIGGER reject_domain_delete
             BEFORE DELETE ON domains
             BEGIN
                 SELECT RAISE(ABORT, 'domain rows must not be replaced');
             END",
        )
        .await
        .unwrap();
    let delete_attempt = guard_connection
        .execute_unprepared("DELETE FROM domains WHERE id = 'domain-a'")
        .await;
    assert!(
        delete_attempt.is_err(),
        "delete guard must reject the previous delete-and-insert update strategy"
    );

    let updated = repository
        .update_domain(
            "domain-a",
            DomainPatch {
                name: Some("Domain A Updated".to_string()),
                enabled: Some(false),
                mirror_root_dn: Some("OU=Updated,DC=a,DC=example,DC=com".to_string()),
                quarantine_ou_dn: Some("OU=UpdatedQuarantine,DC=a,DC=example,DC=com".to_string()),
                upn_suffix: Some("updated.example.com".to_string()),
                person_id_attribute: Some("extensionAttribute2".to_string()),
                managed_group_id_attribute: Some("extensionAttribute10".to_string()),
                syncer_key_hash: Some("hash:new-syncer-key".to_string()),
            },
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(updated.name, "Domain A Updated");
    assert!(!updated.enabled);
    assert_eq!(updated.mirror_root_dn, "OU=Updated,DC=a,DC=example,DC=com");
    assert_eq!(
        updated.quarantine_ou_dn,
        "OU=UpdatedQuarantine,DC=a,DC=example,DC=com"
    );
    assert_eq!(updated.upn_suffix, "updated.example.com");
    assert_eq!(updated.person_id_attribute, "extensionAttribute2");
    assert_eq!(updated.managed_group_id_attribute, "extensionAttribute10");
    assert_eq!(updated.syncer_key_hash, "hash:new-syncer-key");
    assert_eq!(updated.applied_directory_revision, 7);
    assert_eq!(updated.applied_credential_revision, 3);

    drop(repository);
    drop(guard_connection);
    let _ = std::fs::remove_file(database_path);
}

#[tokio::test]
async fn repository_same_channel_concurrent_confirmations_do_not_move_backward() {
    let (database_url, database_path) =
        sqlite_file_database_url("same_channel_concurrent_confirmations");
    let repository = sqlite_file_repository(&database_url).await;

    seed_directory_revisions(&repository, 7).await;

    let newer_repository = Repository::connect(&database_url).await.unwrap();
    let older_repository = Repository::connect(&database_url).await.unwrap();
    let (newer_result, older_result) = tokio::join!(
        newer_repository.confirm_directory_revision("domain-a", 7),
        older_repository.confirm_directory_revision("domain-a", 6)
    );

    newer_result.unwrap();
    let _ = older_result;
    assert!(
        repository
            .confirm_directory_revision("domain-a", 6)
            .await
            .is_err()
    );
    let domain = repository.get_domain("domain-a").await.unwrap().unwrap();

    assert_eq!(domain.applied_directory_revision, 7);
    assert_eq!(domain.applied_credential_revision, 0);

    drop(repository);
    drop(newer_repository);
    drop(older_repository);
    let _ = std::fs::remove_file(database_path);
}

#[tokio::test]
async fn repository_rejects_confirm_revision_outside_channel_bounds() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch("1001", "zhangsan@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();
    repository
        .confirm_directory_revision("domain-a", 1)
        .await
        .unwrap();

    assert!(
        repository
            .confirm_directory_revision("domain-a", 0)
            .await
            .is_err()
    );
    assert!(
        repository
            .confirm_credential_revision("domain-a", 1)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn repository_rejects_pull_revision_ahead_of_domain_progress() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch("1001", "zhangsan@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();
    repository
        .change_user_password(
            "1001",
            UserCredentialInput {
                password_ciphertext: "cipher:first".to_string(),
                password_verifier: "verify:first".to_string(),
            },
        )
        .await
        .unwrap();

    assert!(
        repository
            .list_directory_changed_after("domain-a", 1, false, 100)
            .await
            .is_err()
    );
    assert!(
        repository
            .list_credentials_changed_after("domain-a", 1, false, 100)
            .await
            .is_err()
    );
}
