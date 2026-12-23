use super::*;

impl Flow {
    pub(super) async fn stage_policy(&mut self) {
        let database = self.database.clone();
        let state = self.state.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        // 刷新必须遵守客户端当前策略和允许的资源范围。
        let policy_now = now_seconds();
        seed_grant_refresh(
            &database,
            SeedGrant {
                grant_id: "alice-policy-grant",
                person_id: "person-alice",
                sid: SID_A3,
                client_id: &client_a_id,
                resource: "https://api.example",
                refresh_hash: "alice-policy-refresh",
                now: policy_now,
            },
        )
        .await;
        database
            .execute_unprepared(&format!(
                "UPDATE issuer_clients SET allow_refresh = FALSE \
             WHERE issuer = '{ISSUER_A}' AND client_id = '{client_a_id}'"
            ))
            .await
            .unwrap();
        let (status, _, _) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", "alice-policy-refresh"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        database
            .execute_unprepared(&format!(
                "UPDATE issuer_clients SET allow_refresh = TRUE, \
             allowed_resources = '[\"https://other.example\"]' \
             WHERE issuer = '{ISSUER_A}' AND client_id = '{client_a_id}'"
            ))
            .await
            .unwrap();
        let (status, _, _) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", "alice-policy-refresh"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        database
            .execute_unprepared(&format!(
                "UPDATE issuer_clients SET allowed_resources = '[\"https://api.example\"]' \
             WHERE issuer = '{ISSUER_A}' AND client_id = '{client_a_id}'"
            ))
            .await
            .unwrap();

        // 用户撤销自己的同意，不能误伤同客户端其他人员的 refresh token。
        database
            .execute_unprepared(&format!(
                "INSERT INTO consents \
             (issuer, person_id, client_id, scopes, trust_version, granted_at, revoked_at) \
             VALUES ('{ISSUER_A}', 'person-bob', '{client_a_id}', \
                     '[\"openid\",\"offline_access\"]', 1, {policy_now}, NULL)"
            ))
            .await
            .unwrap();
        seed_grant_refresh(
            &database,
            SeedGrant {
                grant_id: "bob-consent-grant",
                person_id: "person-bob",
                sid: "bob-consent-sid",
                client_id: &client_a_id,
                resource: "https://api.example",
                refresh_hash: "bob-consent-refresh",
                now: policy_now,
            },
        )
        .await;
        let (status, _, _) = send_json(
            &state,
            "DELETE",
            &format!("/api/oauth2/consents/{client_a_id}"),
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("x-adscope-session-token", SESSION_A3.to_string()),
                ("x-adscope-csrf-token", "csrf-sid-a3".to_string()),
            ],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let bob_refresh = database
            .query_one_raw(Statement::from_string(
                DatabaseBackend::Postgres,
                "SELECT state FROM refresh_tokens WHERE token_hash = 'bob-consent-refresh'",
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            bob_refresh.try_get::<String>("", "state").unwrap(),
            "current"
        );
        let bob_grant = database
            .query_one_raw(Statement::from_string(
                DatabaseBackend::Postgres,
                "SELECT revoked_at FROM grants WHERE grant_id = 'bob-consent-grant'",
            ))
            .await
            .unwrap()
            .unwrap();
        assert!(
            bob_grant
                .try_get::<Option<i64>>("", "revoked_at")
                .unwrap()
                .is_none()
        );
        let alice_refresh = database
            .query_one_raw(Statement::from_string(
                DatabaseBackend::Postgres,
                "SELECT state FROM refresh_tokens WHERE token_hash = 'alice-policy-refresh'",
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            alice_refresh.try_get::<String>("", "state").unwrap(),
            "revoked"
        );
    }
}
