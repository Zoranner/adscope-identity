use adscope_store::*;
use sea_orm::{ConnectionTrait, Database};

#[path = "support/repository.rs"]
mod support;

use support::*;

#[tokio::test]
async fn repository_schema_rejects_negative_revisions() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    let repository = Repository::from_connection(db.clone());
    repository.initialize_schema().await.unwrap();

    assert!(
        db.execute_unprepared(
            "UPDATE sync_metadata SET directory_revision = -1 WHERE key = 'current'"
        )
        .await
        .is_err()
    );
    assert!(
        db.execute_unprepared(
            "INSERT INTO domains (
                id,
                name,
                enabled,
                mirror_root_dn,
                quarantine_ou_dn,
                upn_suffix,
                person_id_attribute,
                managed_group_id_attribute,
                connector_key_hash,
                applied_directory_revision,
                applied_credential_revision
            ) VALUES (
                'bad-domain',
                'Bad Domain',
                1,
                'OU=Mirror,DC=bad,DC=example,DC=com',
                'OU=Quarantine,DC=bad,DC=example,DC=com',
                'bad.example.com',
                'extensionAttribute1',
                'adminDescription',
                'hash:syncer-key',
                -1,
                0
            )"
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn repository_stores_only_current_credential() {
    let repository = sqlite_repository().await;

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
    repository
        .change_user_password(
            "1001",
            UserCredentialInput {
                password_ciphertext: "cipher:latest".to_string(),
                password_verifier: "verify:latest".to_string(),
            },
        )
        .await
        .unwrap();

    let credentials = repository
        .list_credentials_changed_after("domain-a", 0, false, 100)
        .await
        .unwrap();

    assert_eq!(credentials.credentials.len(), 1);
    assert_eq!(credentials.credentials[0].person_id, "1001");
    assert_eq!(
        credentials.credentials[0].password_ciphertext,
        "cipher:latest"
    );
    assert_eq!(credentials.credentials[0].changed_revision, 2);
    assert_eq!(
        repository
            .get_credential_record("1001")
            .await
            .unwrap()
            .unwrap()
            .password_ciphertext,
        "cipher:latest"
    );
}

#[tokio::test]
async fn repository_schema_uses_group_ou_and_member_person_ids_column_names() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    let repository = Repository::from_connection(db.clone());
    repository.initialize_schema().await.unwrap();

    db.execute_unprepared(
        "INSERT INTO groups (
            id,
            name,
            organizational_unit_id,
            member_person_ids,
            changed_revision
        ) VALUES (
            'schema-check',
            'Schema Check',
            'ou-root',
            '[\"1001\"]',
            0
        )",
    )
    .await
    .unwrap();

    assert!(
        db.execute_unprepared(
            "INSERT INTO groups (
                id,
                name,
                organizational_unit_id,
                unknown_member_column,
                changed_revision
            ) VALUES (
                'old-schema-check',
                'Old Schema Check',
                'ou-root',
                '[\"1001\"]',
                0
            )"
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn repository_ping_reports_connection_state() {
    let repository = sqlite_repository().await;
    repository.ping().await.unwrap();

    let disconnected = Repository::from_connection(Default::default());
    assert!(disconnected.ping().await.is_err());
}
