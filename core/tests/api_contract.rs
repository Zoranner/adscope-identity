use adscope_protocol::UserStatus;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use serde_json::json;
use tower::ServiceExt;

#[path = "support/api.rs"]
mod support;

use support::*;

#[tokio::test]
async fn health_is_live_and_center_endpoints_require_workload_key() {
    let env = test_env().await;
    let health = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);

    for path in ["/.well-known/openid-configuration", "/oauth2/authorize"] {
        let response = env
            .app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }

    let login = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "username": "alice", "password": "x" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::UNAUTHORIZED);
}
#[tokio::test]
async fn admin_requires_fresh_webauthn_and_an_admin_role() {
    let env = test_env().await;
    env.repository
        .upsert_directory(
            Vec::new(),
            vec![directory_patch("plain-1", "plain", UserStatus::Active)],
            Vec::new(),
        )
        .await
        .unwrap();
    let version = env
        .repository
        .get_security_version("plain-1")
        .await
        .unwrap();
    env.validator.insert(
        "plain-token",
        session_context(
            "plain-1",
            now_seconds(),
            "webauthn",
            &["webauthn"],
            version,
            "plain-csrf",
        ),
    );
    env.validator.insert(
        "password-admin-token",
        session_context(
            "admin-1",
            now_seconds(),
            "pwd",
            &["pwd"],
            env.repository
                .get_security_version("admin-1")
                .await
                .unwrap(),
            "password-admin-csrf",
        ),
    );
    env.validator.insert(
        "stale-admin-token",
        session_context(
            "admin-1",
            now_seconds() - 1000,
            "webauthn",
            &["webauthn"],
            env.repository
                .get_security_version("admin-1")
                .await
                .unwrap(),
            "stale-admin-csrf",
        ),
    );

    let password_admin = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/admin/users",
            Some("password-admin-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(password_admin.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(password_admin).await["error"], "reauth_required");

    let stale_admin = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/admin/users",
            Some("stale-admin-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(stale_admin.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(stale_admin).await["error"], "reauth_required");

    let plain = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/admin/users",
            Some("plain-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(plain.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(plain).await["error"], "forbidden");

    let allowed = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/admin/users",
            Some("admin-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);

    let old_management_cookie = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/users")
                .header(header::COOKIE, "adscope_management=legacy-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_management_cookie.status(), StatusCode::UNAUTHORIZED);
}
#[tokio::test]
async fn roles_are_managed_with_audit_and_disable_delete_bump_security_version() {
    let env = test_env().await;
    let person_id = create_user(&env).await;

    let assigned = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            "/api/admin/roles",
            Some("admin-token"),
            Some("admin-csrf"),
            Some(json!({ "person_id": person_id, "role": "directory_admin" })),
        ))
        .await
        .unwrap();
    assert_eq!(assigned.status(), StatusCode::OK);

    let listed = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            &format!("/api/admin/roles?person_id={person_id}"),
            Some("admin-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    assert_eq!(
        json_body(listed).await["roles"][0]["role"],
        "directory_admin"
    );

    let revoked = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::DELETE,
            &format!("/api/admin/roles/{person_id}/directory_admin"),
            Some("admin-token"),
            Some("admin-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);

    let disable = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            &format!("/api/admin/users/{person_id}/disable"),
            Some("admin-token"),
            Some("admin-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(disable.status(), StatusCode::OK);
    assert_eq!(
        env.repository
            .get_security_version(&person_id)
            .await
            .unwrap(),
        2
    );

    let snapshot = env
        .state
        .identity_api()
        .security_snapshot(&person_id)
        .await
        .unwrap();
    assert!(!snapshot.active);
    assert_eq!(snapshot.security_version, 2);

    let enable = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            &format!("/api/admin/users/{person_id}/enable"),
            Some("admin-token"),
            Some("admin-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(enable.status(), StatusCode::OK);
    assert_eq!(
        env.repository
            .get_security_version(&person_id)
            .await
            .unwrap(),
        2
    );

    let deleted = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::DELETE,
            &format!("/api/admin/users/{person_id}"),
            Some("admin-token"),
            Some("admin-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        env.repository
            .get_security_version(&person_id)
            .await
            .unwrap(),
        3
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
    let events = audit["events"].as_array().unwrap();
    assert!(
        events
            .iter()
            .any(|event| event["action"] == "role.assigned")
    );
    assert!(events.iter().any(|event| event["action"] == "user.deleted"));
}
#[tokio::test]
async fn internal_http_endpoints_are_removed() {
    let env = test_env().await;
    let password = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/internal/auth/password")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "username": "missing", "password": "x" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(password.status(), StatusCode::NOT_FOUND);

    let snapshot = env
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/internal/people/missing/security")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(snapshot.status(), StatusCode::NOT_FOUND);
}
