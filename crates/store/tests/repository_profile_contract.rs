use adscope_protocol::*;
use adscope_store::*;
use std::collections::BTreeMap;
#[path = "support/repository.rs"]
mod support;

use support::*;

#[tokio::test]
async fn repository_returns_current_state_after_multiple_updates() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            vec![OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "研发部".to_string(),
                parent_id: None,
                changed_revision: 0,
            }],
            vec![user_patch("1001", "first@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();
    repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch("1001", "latest@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();

    let batch = repository
        .list_directory_changed_after("domain-a", 0, false, 100)
        .await
        .unwrap();

    assert_eq!(batch.users.len(), 1);
    assert_eq!(batch.users[0].email.as_deref(), Some("latest@example.com"));
    assert_eq!(batch.users[0].changed_revision, 2);
    assert_eq!(batch.server_revision, 2);
    assert_eq!(batch.batch_revision, 2);
}

#[tokio::test]
async fn repository_updates_only_user_contact_fields() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            Vec::new(),
            vec![UserDirectoryPatch {
                mobile: Some("13800000000".to_string()),
                telephone: Some("021-10000000".to_string()),
                ..user_patch("1001", "old@example.com")
            }],
            Vec::new(),
        )
        .await
        .unwrap();
    let (user, revision) = repository
        .update_user_contact(
            "1001",
            UserContactPatch {
                email: Some("new@example.com".to_string()),
                mobile: Some("13900000000".to_string()),
                telephone: Some("021-20000000".to_string()),
            },
        )
        .await
        .unwrap();

    assert_eq!(revision, 2);
    assert_eq!(user.person_id, "1001");
    assert_eq!(user.username, "1001");
    assert_eq!(user.display_name, "1001");
    assert_eq!(user.email.as_deref(), Some("new@example.com"));
    assert_eq!(user.mobile.as_deref(), Some("13900000000"));
    assert_eq!(user.telephone.as_deref(), Some("021-20000000"));
    assert_eq!(user.organizational_unit_id, "ou-rd");
    assert_eq!(user.status, UserStatus::Active);
    assert_eq!(user.changed_revision, 2);
}

#[tokio::test]
async fn repository_returns_ou_dn_context_when_user_changes_after_confirmed_revision() {
    let repository = sqlite_repository().await;

    repository
        .upsert_directory(
            vec![OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "研发部".to_string(),
                parent_id: None,
                changed_revision: 0,
            }],
            vec![user_patch("1001", "first@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();
    repository
        .confirm_directory_revision("domain-a", 1)
        .await
        .unwrap();
    repository
        .upsert_directory(
            Vec::new(),
            vec![user_patch("1001", "latest@example.com")],
            Vec::new(),
        )
        .await
        .unwrap();

    let batch = repository
        .list_directory_changed_after("domain-a", 1, false, 100)
        .await
        .unwrap();

    assert!(batch.organizational_units.is_empty());
    assert_eq!(
        batch.organizational_unit_dns.get("ou-rd"),
        Some(&"OU=研发部,OU=Mirror,DC=a,DC=example,DC=com".to_string())
    );
    assert_eq!(batch.users.len(), 1);
    assert_eq!(batch.users[0].email.as_deref(), Some("latest@example.com"));
    assert_eq!(batch.batch_revision, 2);
}

#[tokio::test]
async fn repository_returns_parent_dn_context_when_child_ou_changes_after_confirmed_revision() {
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
    repository
        .confirm_directory_revision("domain-a", 1)
        .await
        .unwrap();
    repository
        .upsert_directory(
            vec![OrganizationalUnit {
                id: "ou-child".to_string(),
                name: "Renamed Child".to_string(),
                parent_id: Some("ou-root".to_string()),
                changed_revision: 0,
            }],
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();

    let batch = repository
        .list_directory_changed_after("domain-a", 1, false, 100)
        .await
        .unwrap();

    assert_eq!(batch.organizational_units.len(), 1);
    assert_eq!(batch.organizational_units[0].id, "ou-child");
    assert_eq!(batch.organizational_units[0].name, "Renamed Child");
    assert_eq!(
        batch.organizational_unit_dns,
        BTreeMap::from([
            (
                "ou-child".to_string(),
                "OU=Renamed Child,OU=Root,OU=Mirror,DC=a,DC=example,DC=com".to_string(),
            ),
            (
                "ou-root".to_string(),
                "OU=Root,OU=Mirror,DC=a,DC=example,DC=com".to_string(),
            ),
        ])
    );
}
