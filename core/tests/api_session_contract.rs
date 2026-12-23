use axum::http::{Method, StatusCode};
use serde_json::json;
use tower::ServiceExt;

#[path = "support/api.rs"]
mod support;

use support::*;

#[tokio::test]
async fn user_session_updates_contact_and_password_and_invalidates_sessions() {
    let env = test_env().await;
    let person_id = create_user(&env).await;
    assert_eq!(
        env.repository
            .get_security_version(&person_id)
            .await
            .unwrap(),
        1
    );

    let identity = env.state.identity_api();
    assert!(
        identity
            .verify_password("alice", "initial-password")
            .await
            .unwrap()
            .authenticated
    );
    assert!(
        !identity
            .verify_password("alice", "wrong-password")
            .await
            .unwrap()
            .authenticated
    );

    env.validator.insert(
        "alice-token",
        session_context(&person_id, now_seconds(), "pwd", &["pwd"], 1, "alice-csrf"),
    );
    let me = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/me",
            Some("alice-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(me.status(), StatusCode::OK);
    let me = json_body(me).await;
    assert_eq!(me["username"], "alice");
    assert_eq!(me["security_version"], 1);

    let missing_csrf = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::PATCH,
            "/api/me/contact",
            Some("alice-token"),
            None,
            Some(json!({ "email": "new@example.com", "mobile": null, "telephone": null })),
        ))
        .await
        .unwrap();
    assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);

    let contact = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::PATCH,
            "/api/me/contact",
            Some("alice-token"),
            Some("alice-csrf"),
            Some(json!({ "email": "new@example.com", "mobile": null, "telephone": null })),
        ))
        .await
        .unwrap();
    assert_eq!(contact.status(), StatusCode::OK);
    assert_eq!(
        json_body(contact).await["profile"]["email"],
        "new@example.com"
    );

    let wrong_current = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            "/api/me/password",
            Some("alice-token"),
            Some("alice-csrf"),
            Some(json!({
                "current_password": "wrong",
                "new_password": "new-password"
            })),
        ))
        .await
        .unwrap();
    assert_eq!(wrong_current.status(), StatusCode::UNAUTHORIZED);

    let changed = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            "/api/me/password",
            Some("alice-token"),
            Some("alice-csrf"),
            Some(json!({
                "current_password": "initial-password",
                "new_password": "new-password"
            })),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(
        env.repository
            .get_security_version(&person_id)
            .await
            .unwrap(),
        2
    );

    let after_change = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/me",
            Some("alice-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(after_change.status(), StatusCode::UNAUTHORIZED);

    let identity = env.state.identity_api();
    assert!(
        !identity
            .verify_password("alice", "initial-password")
            .await
            .unwrap()
            .authenticated
    );
    assert!(
        identity
            .verify_password("alice", "new-password")
            .await
            .unwrap()
            .authenticated
    );
}
#[tokio::test]
async fn revoking_all_sessions_bumps_security_version_and_invalidates_sessions() {
    let env = test_env().await;
    let person_id = create_user(&env).await;
    env.validator.insert(
        "user-token",
        session_context(
            &person_id,
            now_seconds(),
            "pwd",
            &["pwd"],
            env.repository
                .get_security_version(&person_id)
                .await
                .unwrap(),
            "user-csrf",
        ),
    );

    let response = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            &format!("/api/admin/users/{person_id}/revoke-sessions"),
            Some("admin-token"),
            Some("admin-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        env.repository
            .get_security_version(&person_id)
            .await
            .unwrap(),
        2
    );
    assert!(
        env.validator
            .validate(ISSUER_A, "user-token")
            .await
            .unwrap()
            .is_none()
    );

    let audit = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/admin/audit?limit=50",
            Some("admin-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    let audit = json_body(audit).await;
    assert!(
        audit["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["action"] == "user.sessions_revoked")
    );

    let missing = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            "/api/admin/users/missing-person/revoke-sessions",
            Some("admin-token"),
            Some("admin-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
