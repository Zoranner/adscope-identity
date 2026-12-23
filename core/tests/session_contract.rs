use std::sync::{Arc, Mutex};

use adscope_protocol::PersonSecuritySnapshot;
use adscope_store::session::SessionStore;
use axum::http::StatusCode;
use sea_orm::{ConnectionTrait, Database};
use serde_json::json;

#[path = "support/session.rs"]
mod support;

use support::*;

#[tokio::test]
#[ignore = "requires ADSCOPE_TEST_POSTGRES_URL pointing at a disposable PostgreSQL database"]
async fn session_flow_covers_cookie_csrf_reauth_lockout_and_revocation() {
    let database_url = std::env::var("ADSCOPE_TEST_POSTGRES_URL").unwrap();
    let session_store = SessionStore::connect(&database_url).await.unwrap();
    session_store.initialize_schema().await.unwrap();
    session_store.initialize_schema().await.unwrap();
    let database = Database::connect(&database_url).await.unwrap();
    database
        .execute_unprepared(
            "TRUNCATE sessions, login_limits, audit_events, grants, refresh_tokens, \
             access_tokens, backchannel_tasks CASCADE",
        )
        .await
        .unwrap();

    let core_state = Arc::new(MockCore {
        inner: Arc::new(Mutex::new(CoreState {
            snapshot: PersonSecuritySnapshot {
                person_id: "person-alice".to_string(),
                exists: true,
                active: true,
                security_version: 1,
                username: Some("alice".to_string()),
                display_name: Some("Alice".to_string()),
                email: None,
                mobile: None,
                telephone: None,
                groups: vec!["group-a".to_string()],
            },
            password_ok: true,
            admin_allowed: true,
        })),
    });
    let oidc_state = Arc::new(MockOidcRevoker::default());
    let state = build_test_state(&database_url, core_state.clone(), oidc_state.clone()).await;
    let replica_state =
        build_test_state(&database_url, core_state.clone(), oidc_state.clone()).await;

    let login_body = json!({ "username": "alice", "password": "correct" });
    let (status, headers, body) = send(
        &state,
        "POST",
        "/api/auth/login",
        portal_headers(PORTAL_KEY_A, None, None),
        Some(login_body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["authenticated"], true);
    assert_eq!(body["acr"], "pwd");
    assert!(body.get("access_token").is_none());
    let csrf1 = body["csrf_token"].as_str().unwrap().to_string();
    let (token1, cookie) = session_cookie(&headers).unwrap();
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("Secure"));
    assert!(cookie.contains("SameSite=Lax"));
    assert!(cookie.contains("Path=/"));
    assert!(!body.to_string().contains(&token1));

    let (status, _, session_body) = send(
        &state,
        "GET",
        "/api/auth/session",
        portal_headers(PORTAL_KEY_A, Some(&token1), None),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(session_body["authenticated"], true);
    assert_eq!(session_body["issuer"], ISSUER_A);
    let (status, _, _) = send(
        &replica_state,
        "GET",
        "/api/auth/session",
        portal_headers(PORTAL_KEY_A, Some(&token1), None),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let session_api = state.session_api();
    let context = session_api
        .validate_token(ISSUER_A, &token1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(context.person_id, "person-alice");
    let sid1 = context.sid.clone();
    assert!(
        session_api
            .validate_token(ISSUER_B, &token1)
            .await
            .unwrap()
            .is_none()
    );

    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/unlock",
        portal_headers(PORTAL_KEY_A, Some(&token1), Some(&csrf1)),
        Some(json!({ "username": "locked-user" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/logout",
        portal_headers(PORTAL_KEY_A, Some(&token1), None),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, headers, _) = send(
        &state,
        "POST",
        "/api/auth/logout",
        portal_headers(PORTAL_KEY_A, Some(&token1), Some(&csrf1)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(session_cookie(&headers).unwrap().1.contains("Max-Age=0"));
    let (status, _, _) = send(
        &replica_state,
        "GET",
        "/api/auth/session",
        portal_headers(PORTAL_KEY_A, Some(&token1), None),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    assert!(session_api.get_session(&sid1).await.unwrap().is_none());
    assert_eq!(oidc_state.events.lock().unwrap().len(), 1);

    // 第二次登录：验证密码重新认证、CSRF 轮换与 WebAuthn 重新认证。
    let (status, headers, body) = send(
        &state,
        "POST",
        "/api/auth/login",
        portal_headers(PORTAL_KEY_A, None, None),
        Some(login_body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token2 = session_cookie(&headers).unwrap().0;
    let csrf2 = body["csrf_token"].as_str().unwrap().to_string();

    let (status, _, body) = send(
        &state,
        "POST",
        "/api/auth/reauth/password",
        portal_headers(PORTAL_KEY_A, Some(&token2), Some(&csrf2)),
        Some(json!({ "password": "correct" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let csrf3 = body["csrf_token"].as_str().unwrap().to_string();
    assert_ne!(csrf2, csrf3);

    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/logout",
        portal_headers(PORTAL_KEY_A, Some(&token2), Some(&csrf2)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/reauth/webauthn/options",
        portal_headers(PORTAL_KEY_A, Some(&token2), None),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, options) = send(
        &state,
        "POST",
        "/api/auth/reauth/webauthn/options",
        portal_headers(PORTAL_KEY_A, Some(&token2), Some(&csrf3)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(options["challenge_id"], "challenge-1");

    let (status, _, body) = send(
        &state,
        "POST",
        "/api/auth/reauth/webauthn/complete",
        portal_headers(PORTAL_KEY_A, Some(&token2), Some(&csrf3)),
        Some(json!({
            "challenge_id": "challenge-1",
            "credential_id": "credential",
            "client_data_json": "e30",
            "authenticator_data": "AAAA",
            "signature": "AAAA"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["acr"], "webauthn");
    let csrf4 = body["csrf_token"].as_str().unwrap().to_string();
    assert_ne!(csrf3, csrf4);

    for _ in 0..3 {
        let (status, _, _) = send(
            &state,
            "POST",
            "/api/auth/login",
            portal_headers_with_ip(PORTAL_KEY_A, "10.0.0.9", None, None),
            Some(json!({ "username": "locked-user", "password": "wrong" })),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/login",
        portal_headers_with_ip(PORTAL_KEY_A, "10.0.0.9", None, None),
        Some(json!({ "username": "locked-user", "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/unlock",
        portal_headers(PORTAL_KEY_A, Some(&token2), Some(&csrf4)),
        Some(json!({ "username": "locked-user", "ip": "10.0.0.9" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/login",
        portal_headers_with_ip(PORTAL_KEY_A, "10.0.0.9", None, None),
        Some(json!({ "username": "locked-user", "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 密码重新认证同样受登录失败限流约束，管理员解锁后恢复。
    for _ in 0..3 {
        let (status, _, _) = send(
            &state,
            "POST",
            "/api/auth/reauth/password",
            portal_headers_with_ip(PORTAL_KEY_A, "10.0.0.8", Some(&token2), Some(&csrf4)),
            Some(json!({ "password": "wrong" })),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/reauth/password",
        portal_headers_with_ip(PORTAL_KEY_A, "10.0.0.8", Some(&token2), Some(&csrf4)),
        Some(json!({ "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/unlock",
        portal_headers(PORTAL_KEY_A, Some(&token2), Some(&csrf4)),
        Some(json!({ "username": "alice", "ip": "10.0.0.8" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(
        &state,
        "POST",
        "/api/auth/reauth/password",
        portal_headers_with_ip(PORTAL_KEY_A, "10.0.0.8", Some(&token2), Some(&csrf4)),
        Some(json!({ "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 安全版本变化时，旧会话在下一次校验时立即失效并入队撤销事件。
    core_state.inner.lock().unwrap().snapshot.security_version = 2;
    let (status, _, _) = send(
        &state,
        "GET",
        "/api/auth/session",
        portal_headers(PORTAL_KEY_A, Some(&token2), None),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(oidc_state.events.lock().unwrap().len(), 2);
    assert!(
        session_api
            .validate_token(ISSUER_A, &token2)
            .await
            .unwrap()
            .is_none()
    );

    // 新安全版本下重新登录，并覆盖内部撤销与全部会话撤销接口。
    let (status, headers, body) = send(
        &state,
        "POST",
        "/api/auth/login",
        portal_headers(PORTAL_KEY_A, None, None),
        Some(login_body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token3 = session_cookie(&headers).unwrap().0;
    let csrf5 = body["csrf_token"].as_str().unwrap().to_string();
    let context3 = session_api
        .validate_token(ISSUER_A, &token3)
        .await
        .unwrap()
        .unwrap();
    let sid3 = context3.sid.clone();
    session_api.revoke_session(ISSUER_A, &sid3).await.unwrap();
    assert!(
        session_api
            .validate_token(ISSUER_A, &token3)
            .await
            .unwrap()
            .is_none()
    );

    let (_, headers, _) = send(
        &state,
        "POST",
        "/api/auth/login",
        portal_headers(PORTAL_KEY_A, None, None),
        Some(login_body),
    )
    .await;
    let token4 = session_cookie(&headers).unwrap().0;
    session_api.revoke_person("person-alice").await.unwrap();
    assert!(
        session_api
            .validate_token(ISSUER_A, &token4)
            .await
            .unwrap()
            .is_none()
    );
    let _ = csrf5;
}
