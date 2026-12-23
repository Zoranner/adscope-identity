use adscope_protocol::*;
use adscope_store::*;
use sea_orm::{ConnectionTrait, Database};

#[path = "support/repository.rs"]
mod support;

use support::*;

#[tokio::test]
async fn repository_updates_directory_objects_in_one_revision() {
    let repository = sqlite_repository().await;

    let revision = repository
        .upsert_directory(
            vec![OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "研发部".to_string(),
                parent_id: None,
                changed_revision: 0,
            }],
            vec![UserDirectoryPatch {
                person_id: "1001".to_string(),
                username: "zhangsan".to_string(),
                display_name: "张三".to_string(),
                surname: "张三".to_string(),
                given_name: String::new(),
                email: Some("zhangsan@example.com".to_string()),
                mobile: None,
                telephone: None,
                organizational_unit_id: "ou-rd".to_string(),
                status: UserStatus::Active,
            }],
            vec![Group {
                id: "dev".to_string(),
                name: "Developers".to_string(),
                organizational_unit_id: "ou-rd".to_string(),
                member_person_ids: vec!["1001".to_string()],
                changed_revision: 0,
            }],
        )
        .await
        .unwrap();

    let batch = repository
        .list_directory_changed_after("domain-a", 0, false, 100)
        .await
        .unwrap();

    assert_eq!(revision, 1);
    assert_eq!(batch.server_revision, 1);
    assert_eq!(batch.batch_revision, 1);
    assert_eq!(batch.organizational_units[0].changed_revision, 1);
    assert_eq!(batch.users[0].changed_revision, 1);
    assert_eq!(batch.groups[0].organizational_unit_id, "ou-rd");
    assert_eq!(batch.groups[0].changed_revision, 1);
    assert!(!batch.has_more);
}

#[tokio::test]
async fn repository_gets_user_by_username() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch_with_username(
                "1001",
                "zhangsan",
                "zhangsan@example.com",
            )],
            Vec::new(),
        )
        .await
        .unwrap();

    let user = repository
        .get_user_by_username("zhangsan")
        .await
        .unwrap()
        .unwrap();
    let missing = repository.get_user_by_username("lisi").await.unwrap();

    assert_eq!(user.person_id, "1001");
    assert_eq!(user.username, "zhangsan");
    assert!(missing.is_none());
}

#[tokio::test]
async fn user_person_identifier_is_opaque_and_survives_directory_updates() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch("1001", "zhangsan@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();
    let original = repository.get_user("1001").await.unwrap().unwrap();

    assert!(!original.person_id.is_empty());
    assert_eq!(
        repository
            .get_user(&original.person_id)
            .await
            .unwrap()
            .unwrap(),
        original
    );

    let mut renamed = user_patch("1001", "renamed@example.com");
    renamed.display_name = "Renamed User".to_string();
    repository
        .upsert_directory(Vec::new(), vec![renamed], Vec::new())
        .await
        .unwrap();
    let updated = repository.get_user("1001").await.unwrap().unwrap();

    assert_eq!(updated.person_id, original.person_id);
    assert_eq!(updated.display_name, "Renamed User");

    repository.delete_user("1001").await.unwrap();
    let (recreated, _, _) = repository
        .create_user_with_initial_credential(UserCreateInput {
            directory: new_user_directory("1001", "rehired@example.com"),
            credential: UserCredentialInput {
                password_ciphertext: "ciphertext".to_string(),
                password_verifier: "verifier".to_string(),
            },
        })
        .await
        .unwrap()
        .unwrap();

    assert_ne!(recreated.person_id, original.person_id);
}

#[tokio::test]
async fn repository_rejects_duplicate_usernames() {
    let repository = sqlite_repository().await;

    let result = repository
        .upsert_directory(
            Vec::new(),
            vec![
                user_patch_with_username("1001", "zhangsan", "first@example.com"),
                user_patch_with_username("1002", "zhangsan", "second@example.com"),
            ],
            Vec::new(),
        )
        .await;
    let users = repository
        .list_users(UserListFilter::default())
        .await
        .unwrap();

    assert!(result.is_err());
    assert!(users.is_empty());
}

#[tokio::test]
async fn create_user_with_initial_credential_rolls_back_everything_when_credential_insert_fails() {
    let database = Database::connect("sqlite::memory:").await.unwrap();
    let repository = Repository::from_connection(database.clone());
    repository.initialize_schema().await.unwrap();
    repository.seed_domain(domain()).await.unwrap();
    database
        .execute_unprepared(
            r#"
CREATE TRIGGER reject_initial_user_credential
BEFORE INSERT ON user_credentials
BEGIN
    SELECT RAISE(ABORT, 'test credential insert failure');
END
"#,
        )
        .await
        .unwrap();

    let result = repository
        .create_user_with_initial_credential(UserCreateInput {
            directory: new_user_directory("zhangsan", "zhangsan@example.com"),
            credential: UserCredentialInput {
                password_ciphertext: "ciphertext".to_string(),
                password_verifier: "verifier".to_string(),
            },
        })
        .await;

    assert!(result.is_err());
    assert!(
        repository
            .list_users(UserListFilter::default())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        repository
            .get_credential_record("1001")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(repository.current_directory_revision().await.unwrap(), 0);
    assert_eq!(repository.current_credential_revision().await.unwrap(), 0);
}

#[tokio::test]
async fn create_user_with_initial_credential_returns_user_and_both_revisions() {
    let repository = sqlite_repository().await;

    let (user, directory_revision, credential_revision) = repository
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

    assert!(!user.person_id.is_empty());
    assert_eq!(directory_revision, 1);
    assert_eq!(credential_revision, 1);
    assert_eq!(
        repository
            .get_credential_record(&user.person_id)
            .await
            .unwrap()
            .unwrap()
            .changed_revision,
        1
    );
}

#[tokio::test]
async fn creating_users_assigns_unique_person_ids() {
    let repository = sqlite_repository().await;

    let (first, _, _) = repository
        .create_user_with_initial_credential(UserCreateInput {
            directory: new_user_directory("first", "first@example.com"),
            credential: UserCredentialInput {
                password_ciphertext: "ciphertext".to_string(),
                password_verifier: "verifier".to_string(),
            },
        })
        .await
        .unwrap()
        .unwrap();
    let (second, _, _) = repository
        .create_user_with_initial_credential(UserCreateInput {
            directory: new_user_directory("second", "second@example.com"),
            credential: UserCredentialInput {
                password_ciphertext: "ciphertext".to_string(),
                password_verifier: "verifier".to_string(),
            },
        })
        .await
        .unwrap()
        .unwrap();

    assert!(!first.person_id.is_empty());
    assert!(!second.person_id.is_empty());
    assert_ne!(first.person_id, second.person_id);
}
