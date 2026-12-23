use super::{NewAuditEvent, ReauthUpdate, SessionRecord, SessionStore};

fn audit(action: &str) -> NewAuditEvent {
    NewAuditEvent {
        occurred_at: 100,
        issuer: Some("https://auth-a.example.com".to_string()),
        actor_person_id: Some("person-alice".to_string()),
        action: action.to_string(),
        outcome: "success".to_string(),
        reason_code: None,
        target: Some("sid-1".to_string()),
    }
}

#[tokio::test]
async fn reauth_update_requires_the_expected_security_version() {
    let store = SessionStore::connect("sqlite::memory:").await.unwrap();
    store.initialize_schema().await.unwrap();
    let record = SessionRecord {
        sid: "sid-1".to_string(),
        token_hash: "token-hash".to_string(),
        issuer: "https://auth-a.example.com".to_string(),
        person_id: "person-alice".to_string(),
        auth_time: 100,
        last_seen_at: 100,
        idle_expires_at: 1_000,
        absolute_expires_at: 2_000,
        security_version: 1,
        acr: "pwd".to_string(),
        amr: vec!["pwd".to_string()],
        csrf_token: "csrf-1".to_string(),
        revoked_at: None,
    };
    let login_audit = audit("login.succeeded");
    store
        .create_session_with_audit(&record, &login_audit)
        .await
        .unwrap();

    let reauth_audit = audit("session.reauthenticated");
    let amr = ["pwd".to_string()];
    let updated = store
        .update_reauth(&ReauthUpdate {
            sid: &record.sid,
            expected_security_version: 1,
            auth_time: 200,
            acr: "pwd",
            amr: &amr,
            security_version: 1,
            csrf_token: "csrf-2",
            audit: &reauth_audit,
        })
        .await
        .unwrap();
    assert!(updated);

    let stale = store
        .update_reauth(&ReauthUpdate {
            sid: &record.sid,
            expected_security_version: 0,
            auth_time: 300,
            acr: "webauthn",
            amr: &amr,
            security_version: 1,
            csrf_token: "csrf-3",
            audit: &reauth_audit,
        })
        .await
        .unwrap();
    assert!(!stale);

    let current = store.find_by_sid(&record.sid).await.unwrap().unwrap();
    assert_eq!(current.auth_time, 200);
    assert_eq!(current.csrf_token, "csrf-2");
}
