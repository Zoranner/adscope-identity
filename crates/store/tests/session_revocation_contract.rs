use adscope_store::{
    initialize_schema,
    oidc::BackchannelTaskRecord,
    session::{NewAuditEvent, SessionStore},
};
use sea_orm::{ConnectionTrait, Database};

const ISSUER_A: &str = "https://auth-a.example.com";
const ISSUER_B: &str = "https://auth-b.example.com";

#[tokio::test]
#[ignore = "requires ADSCOPE_TEST_POSTGRES_URL pointing at a disposable PostgreSQL database"]
async fn postgres_revokes_session_and_oidc_state_atomically() {
    let database_url = std::env::var("ADSCOPE_TEST_POSTGRES_URL")
        .expect("ADSCOPE_TEST_POSTGRES_URL must point at a disposable PostgreSQL database");
    let database = Database::connect(&database_url).await.unwrap();
    initialize_schema(&database).await.unwrap();
    initialize_schema(&database).await.unwrap();
    database
        .execute_unprepared(
            "TRUNCATE sessions, login_limits, audit_events, grants, refresh_tokens, \
             access_tokens, backchannel_tasks CASCADE",
        )
        .await
        .unwrap();

    insert_session(&database, "sid-1", "hash-1", ISSUER_A, "person-1").await;
    insert_grant(
        &database, "grant-1", "client-1", "person-1", "sid-1", ISSUER_A,
    )
    .await;
    insert_tokens(&database, "grant-1", "client-1", "person-1", ISSUER_A).await;
    database
        .execute_unprepared(
            "INSERT INTO backchannel_tasks (id, issuer, client_id, sid, person_id, \
             logout_token, uri, attempts, next_attempt_at, delivered_at, last_error) \
             VALUES ('dup-task', 'https://auth-a.example.com', 'other-client', \
                     'other-sid', 'person-1', 'token', 'https://rp.example/backchannel', \
                     0, 1, NULL, NULL)",
        )
        .await
        .unwrap();

    let store = SessionStore::from_connection(database.clone());
    let audit = audit_event("session.revoked");
    let conflicting = vec![task("dup-task", "client-1", "sid-1", "person-1", ISSUER_A)];
    assert!(
        store
            .revoke_session_with_oidc(ISSUER_A, "sid-1", 50, Some(&audit), &conflicting)
            .await
            .is_err()
    );
    assert_eq!(session_revoked_at(&database, "sid-1").await, None);
    assert_eq!(grant_revoked_at(&database, "grant-1").await, None);
    assert_eq!(refresh_state(&database, "rt-1").await, "current");
    assert_eq!(access_revoked_at(&database, "jti-1").await, None);
    assert_eq!(audit_count(&database, "session.revoked").await, 0);

    let tasks = vec![task("task-1", "client-1", "sid-1", "person-1", ISSUER_A)];
    let record = store
        .revoke_session_with_oidc(ISSUER_A, "sid-1", 50, Some(&audit), &tasks)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(record.revoked_at, Some(50));
    assert_eq!(session_revoked_at(&database, "sid-1").await, Some(50));
    assert_eq!(grant_revoked_at(&database, "grant-1").await, Some(50));
    assert_eq!(refresh_state(&database, "rt-1").await, "revoked");
    assert_eq!(access_revoked_at(&database, "jti-1").await, Some(50));
    assert_eq!(audit_count(&database, "session.revoked").await, 1);
    assert_eq!(backchannel_task_count(&database, "task-1").await, 1);

    insert_session(&database, "sid-2", "hash-2", ISSUER_A, "person-1").await;
    insert_grant(
        &database, "grant-2", "client-1", "person-1", "sid-2", ISSUER_A,
    )
    .await;
    insert_tokens(&database, "grant-2", "client-1", "person-1", ISSUER_A).await;
    insert_session(&database, "sid-3", "hash-3", ISSUER_B, "person-1").await;
    insert_grant(
        &database, "grant-3", "client-2", "person-1", "sid-3", ISSUER_B,
    )
    .await;
    insert_tokens(&database, "grant-3", "client-2", "person-1", ISSUER_B).await;
    insert_session(&database, "sid-4", "hash-4", ISSUER_A, "person-2").await;
    insert_grant(
        &database, "grant-4", "client-1", "person-2", "sid-4", ISSUER_A,
    )
    .await;
    insert_tokens(&database, "grant-4", "client-1", "person-2", ISSUER_A).await;

    let person_audit = audit_event("session.revoked_all");
    let person_tasks = vec![
        task("task-2", "client-1", "sid-2", "person-1", ISSUER_A),
        task("task-3", "client-2", "sid-3", "person-1", ISSUER_B),
    ];
    let revoked = store
        .revoke_all_for_person_with_oidc("person-1", 60, Some(&person_audit), &person_tasks)
        .await
        .unwrap();
    assert_eq!(revoked.len(), 2);
    assert_eq!(session_revoked_at(&database, "sid-2").await, Some(60));
    assert_eq!(session_revoked_at(&database, "sid-3").await, Some(60));
    assert_eq!(session_revoked_at(&database, "sid-4").await, None);
    assert_eq!(grant_revoked_at(&database, "grant-2").await, Some(60));
    assert_eq!(grant_revoked_at(&database, "grant-3").await, Some(60));
    assert_eq!(grant_revoked_at(&database, "grant-4").await, None);
    assert_eq!(refresh_state(&database, "rt-2").await, "revoked");
    assert_eq!(access_revoked_at(&database, "jti-2").await, Some(60));
    assert_eq!(audit_count(&database, "session.revoked_all").await, 1);
    assert_eq!(backchannel_task_count(&database, "task-2").await, 1);
    assert_eq!(backchannel_task_count(&database, "task-3").await, 1);
    assert_eq!(backchannel_task_count(&database, "task-4").await, 0);
}

fn audit_event(action: &str) -> NewAuditEvent {
    NewAuditEvent {
        occurred_at: 50,
        issuer: None,
        actor_person_id: None,
        action: action.to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        target: None,
    }
}

fn task(
    id: &str,
    client_id: &str,
    sid: &str,
    person_id: &str,
    issuer: &str,
) -> BackchannelTaskRecord {
    BackchannelTaskRecord {
        id: id.to_string(),
        issuer: issuer.to_string(),
        client_id: client_id.to_string(),
        sid: sid.to_string(),
        person_id: person_id.to_string(),
        logout_token: format!("logout-{id}"),
        uri: "https://rp.example/backchannel".to_string(),
        attempts: 0,
        next_attempt_at: 50,
        delivered_at: None,
        last_error: None,
    }
}

async fn insert_session(
    database: &sea_orm::DatabaseConnection,
    sid: &str,
    hash: &str,
    issuer: &str,
    person_id: &str,
) {
    database
        .execute_unprepared(&format!(
            "INSERT INTO sessions (sid, token_hash, issuer, person_id, auth_time, \
             last_seen_at, idle_expires_at, absolute_expires_at, security_version, acr, \
             amr, csrf_token, revoked_at) VALUES ('{sid}', '{hash}', '{issuer}', \
             '{person_id}', 1, 1, 1000, 2000, 1, 'pwd', '[\"pwd\"]', 'csrf', NULL)"
        ))
        .await
        .unwrap();
}

async fn insert_grant(
    database: &sea_orm::DatabaseConnection,
    grant_id: &str,
    client_id: &str,
    person_id: &str,
    session_sid: &str,
    issuer: &str,
) {
    database
        .execute_unprepared(&format!(
            "INSERT INTO grants (grant_id, issuer, client_id, person_id, session_sid, \
             scopes, resource, security_version, source_code_hash, auth_time, acr, amr, \
             nonce, created_at, revoked_at) VALUES ('{grant_id}', '{issuer}', '{client_id}', \
             '{person_id}', '{session_sid}', '[\"openid\"]', 'https://api.example', 1, \
             NULL, 1, 'pwd', '[\"pwd\"]', NULL, 1, NULL)"
        ))
        .await
        .unwrap();
}

async fn insert_tokens(
    database: &sea_orm::DatabaseConnection,
    grant_id: &str,
    client_id: &str,
    person_id: &str,
    issuer: &str,
) {
    let suffix = grant_id.trim_start_matches("grant-");
    database
        .execute_unprepared(&format!(
            "INSERT INTO refresh_tokens (token_hash, grant_id, issuer, client_id, state, \
             issued_at, idle_expires_at, absolute_expires_at, used_at, replaced_by) \
             VALUES ('rt-{suffix}', '{grant_id}', '{issuer}', '{client_id}', 'current', \
             1, 1000, 2000, NULL, NULL)"
        ))
        .await
        .unwrap();
    database
        .execute_unprepared(&format!(
            "INSERT INTO access_tokens (jti, grant_id, issuer, client_id, person_id, \
             scope, audience, issued_at, expires_at, revoked_at) VALUES ('jti-{suffix}', \
             '{grant_id}', '{issuer}', '{client_id}', '{person_id}', 'openid', \
             'https://api.example', 1, 1000, NULL)"
        ))
        .await
        .unwrap();
}

async fn scalar_i64(database: &sea_orm::DatabaseConnection, sql: &str) -> Option<i64> {
    database
        .query_one_raw(sea_orm::Statement::from_string(
            database.get_database_backend(),
            sql,
        ))
        .await
        .unwrap()
        .and_then(|row| row.try_get::<Option<i64>>("", "value").ok().flatten())
}

async fn session_revoked_at(database: &sea_orm::DatabaseConnection, sid: &str) -> Option<i64> {
    scalar_i64(
        database,
        &format!("SELECT revoked_at AS value FROM sessions WHERE sid = '{sid}'"),
    )
    .await
}

async fn grant_revoked_at(database: &sea_orm::DatabaseConnection, grant_id: &str) -> Option<i64> {
    scalar_i64(
        database,
        &format!("SELECT revoked_at AS value FROM grants WHERE grant_id = '{grant_id}'"),
    )
    .await
}

async fn access_revoked_at(database: &sea_orm::DatabaseConnection, jti: &str) -> Option<i64> {
    scalar_i64(
        database,
        &format!("SELECT revoked_at AS value FROM access_tokens WHERE jti = '{jti}'"),
    )
    .await
}

async fn refresh_state(database: &sea_orm::DatabaseConnection, token_hash: &str) -> String {
    database
        .query_one_raw(sea_orm::Statement::from_string(
            database.get_database_backend(),
            format!("SELECT state FROM refresh_tokens WHERE token_hash = '{token_hash}'"),
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "state")
        .unwrap()
}

async fn audit_count(database: &sea_orm::DatabaseConnection, action: &str) -> i64 {
    scalar_i64(
        database,
        &format!("SELECT COUNT(*) AS value FROM audit_events WHERE action = '{action}'"),
    )
    .await
    .unwrap()
}

async fn backchannel_task_count(database: &sea_orm::DatabaseConnection, id: &str) -> i64 {
    scalar_i64(
        database,
        &format!("SELECT COUNT(*) AS value FROM backchannel_tasks WHERE id = '{id}'"),
    )
    .await
    .unwrap()
}
