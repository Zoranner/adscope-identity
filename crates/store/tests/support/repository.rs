#![allow(dead_code)]

use adscope_protocol::UserStatus;
use adscope_store::{
    DomainRecord, NewUserDirectory, Repository, UserCredentialInput, UserDirectoryPatch,
};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub async fn sqlite_repository() -> Repository {
    let repository = Repository::connect("sqlite::memory:").await.unwrap();
    repository.initialize_schema().await.unwrap();
    repository.seed_domain(domain()).await.unwrap();
    repository
}

pub async fn sqlite_file_repository(database_url: &str) -> Repository {
    let repository = Repository::connect(database_url).await.unwrap();
    repository.initialize_schema().await.unwrap();
    repository.seed_domain(domain()).await.unwrap();
    repository
}

pub fn sqlite_file_database_url(name: &str) -> (String, PathBuf) {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let database_path = std::env::temp_dir().join(format!(
        "adscope-store-{name}-{timestamp}-{}.db",
        std::process::id()
    ));
    let database_url = format!(
        "sqlite://{}?mode=rwc",
        database_path.to_string_lossy().replace('\\', "/")
    );
    (database_url, database_path)
}

pub async fn seed_directory_revisions(repository: &Repository, count: u64) {
    for index in 1..=count {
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
}

pub async fn seed_credential_revisions(repository: &Repository, count: u64) {
    for index in 1..=count {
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
}

pub fn domain() -> DomainRecord {
    DomainRecord {
        id: "domain-a".to_string(),
        name: "Domain A".to_string(),
        enabled: true,
        mirror_root_dn: "OU=Mirror,DC=a,DC=example,DC=com".to_string(),
        quarantine_ou_dn: "OU=Quarantine,DC=a,DC=example,DC=com".to_string(),
        upn_suffix: "a.example.com".to_string(),
        person_id_attribute: "extensionAttribute1".to_string(),
        managed_group_id_attribute: "adminDescription".to_string(),
        syncer_key_hash: "hash:syncer-key".to_string(),
        applied_directory_revision: 0,
        applied_credential_revision: 0,
    }
}

pub fn user_patch(person_id: &str, email: &str) -> UserDirectoryPatch {
    user_patch_with_username(person_id, person_id, email)
}

pub fn user_patch_with_username(
    person_id: &str,
    username: &str,
    email: &str,
) -> UserDirectoryPatch {
    UserDirectoryPatch {
        person_id: person_id.to_string(),
        username: username.to_string(),
        display_name: person_id.to_string(),
        surname: person_id.to_string(),
        given_name: String::new(),
        email: Some(email.to_string()),
        mobile: None,
        telephone: None,
        organizational_unit_id: "ou-rd".to_string(),
        status: UserStatus::Active,
    }
}

pub fn new_user_directory(username: &str, email: &str) -> NewUserDirectory {
    NewUserDirectory {
        username: username.to_string(),
        display_name: username.to_string(),
        surname: username.to_string(),
        given_name: String::new(),
        email: Some(email.to_string()),
        mobile: None,
        telephone: None,
        organizational_unit_id: "ou-rd".to_string(),
        status: UserStatus::Active,
    }
}
