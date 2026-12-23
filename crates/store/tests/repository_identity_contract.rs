use adscope_protocol::*;
use adscope_store::*;
#[path = "support/repository.rs"]
mod support;

use support::*;

#[tokio::test]
async fn deleting_user_removes_credential_group_membership_and_emits_tombstone() {
    let repository = sqlite_repository().await;

    let (user, _, _) = repository
        .create_user_with_initial_credential(UserCreateInput {
            directory: new_user_directory("zhangsan", "zhangsan@example.com"),
            credential: UserCredentialInput {
                password_ciphertext: "ciphertext".to_string(),
                password_verifier: "verifier".to_string(),
            },
        })
        .await
        .unwrap()
        .unwrap();
    repository
        .upsert_directory(
            vec![OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "研发部".to_string(),
                parent_id: None,
                changed_revision: 0,
            }],
            Vec::new(),
            vec![Group {
                id: "dev".to_string(),
                name: "Developers".to_string(),
                organizational_unit_id: "ou-rd".to_string(),
                member_person_ids: vec![user.person_id.clone()],
                changed_revision: 0,
            }],
        )
        .await
        .unwrap();

    let revision = repository
        .delete_user(&user.person_id)
        .await
        .unwrap()
        .unwrap();

    assert!(
        repository
            .get_user(&user.person_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        repository
            .get_credential_record(&user.person_id)
            .await
            .unwrap()
            .is_none()
    );
    let groups = repository.list_groups().await.unwrap();
    assert!(groups[0].member_person_ids.is_empty());
    assert_eq!(groups[0].changed_revision, revision);

    let batch = repository
        .list_directory_changed_after("domain-a", 0, false, 100)
        .await
        .unwrap();
    assert_eq!(batch.deleted_users.len(), 1);
    assert_eq!(batch.deleted_users[0].person_id, user.person_id);
    assert_eq!(batch.deleted_users[0].changed_revision, revision);
    assert!(
        repository
            .delete_user(&user.person_id)
            .await
            .unwrap()
            .is_none()
    );
    let reuse = repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch_with_username(
                &user.person_id,
                "zhangsan-reused",
                "reused@example.com",
            )],
            Vec::new(),
        )
        .await;
    assert!(reuse.is_err());
}

#[tokio::test]
async fn application_admin_roles_are_scoped_to_the_assigned_application() {
    let repository = sqlite_repository().await;

    assert!(
        repository
            .assign_role(
                "person-admin",
                AdminRole::ApplicationAdmin,
                Some("app-a"),
                None,
            )
            .await
            .unwrap()
    );
    assert!(
        repository
            .has_role("person-admin", AdminRole::ApplicationAdmin, Some("app-a"),)
            .await
            .unwrap()
    );
    assert!(
        !repository
            .has_role("person-admin", AdminRole::ApplicationAdmin, Some("app-b"),)
            .await
            .unwrap()
    );
    assert!(
        repository
            .has_role("person-admin", AdminRole::ApplicationAdmin, None)
            .await
            .unwrap()
    );
    assert!(
        !repository
            .has_role("person-admin", AdminRole::IdentityPlatformAdmin, None)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn deleting_ou_rejects_non_empty_and_deletes_empty() {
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
                    id: "ou-child".to_string(),
                    name: "Child".to_string(),
                    parent_id: Some("ou-root".to_string()),
                    changed_revision: 0,
                },
            ],
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();

    assert_eq!(
        repository.delete_ou("ou-root").await.unwrap(),
        DeleteOuOutcome::NotEmpty
    );
    assert_eq!(
        repository.delete_ou("missing").await.unwrap(),
        DeleteOuOutcome::NotFound
    );
    assert_eq!(
        repository.delete_ou("ou-child").await.unwrap(),
        DeleteOuOutcome::Deleted
    );

    let mut directory = new_user_directory("zhangsan", "zhangsan@example.com");
    directory.organizational_unit_id = "ou-root".to_string();
    repository
        .create_user_with_initial_credential(UserCreateInput {
            directory,
            credential: UserCredentialInput {
                password_ciphertext: "ciphertext".to_string(),
                password_verifier: "verifier".to_string(),
            },
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        repository.delete_ou("ou-root").await.unwrap(),
        DeleteOuOutcome::NotEmpty
    );
}
