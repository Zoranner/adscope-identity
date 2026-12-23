use super::*;

impl Flow {
    pub(super) async fn stage_logout(&mut self) {
        let state = self.state.clone();
        let authorize_a = self.authorize_a.clone();
        let code_verifier = self.code_verifier.clone();
        let session_state = self.session_state.clone();
        let backchannel_received = self.backchannel_received.clone();
        let jwks_a = self.jwks_a.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        let database = self.database.clone();
        let rp_url = self.rp_url.clone();
        // 安全版本 2 会话：RP-Initiated Logout 与 Back-Channel Logout。
        let (_, headers, _) = send_raw(
            &state,
            "GET",
            &authorize_a,
            &session_headers(PORTAL_KEY_A, SESSION_A2),
            Vec::new(),
            None,
        )
        .await;
        let location = headers.get(header::LOCATION).unwrap().to_str().unwrap();
        let code = query_param(location, "code").unwrap();
        let (_, _, token_response) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", "https://rp.example/cb"),
                ("code_verifier", code_verifier.as_str()),
            ],
        )
        .await;
        let token_json: Value = serde_json::from_slice(&token_response).unwrap();
        let logout_id_token = token_json["id_token"].as_str().unwrap().to_string();
        let logout_refresh = token_json["refresh_token"].as_str().unwrap().to_string();

        let (status, headers, _) = send_form(
            &state,
            "/oauth2/logout",
            &portal_headers(PORTAL_KEY_A),
            &[
                ("id_token_hint", logout_id_token.as_str()),
                ("post_logout_redirect_uri", "https://rp.example/logout"),
                ("state", "bye"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert!(
            headers
                .get(header::LOCATION)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("https://rp.example/logout?state=bye")
        );
        assert!(
            headers
                .get(header::SET_COOKIE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );
        assert!(
            session_state
                .by_token
                .lock()
                .unwrap()
                .get(SESSION_A2)
                .is_none()
        );
        assert!(
            session_state
                .by_token
                .lock()
                .unwrap()
                .get(SESSION_B)
                .is_some()
        );
        let (status, _, _) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", logout_refresh.as_str()),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        state.maintenance_once().await.unwrap();
        let received = backchannel_received.lock().unwrap().clone();
        assert_eq!(received.len(), 1);
        let logout_claims = verify_jwt(&received[0], &jwks_a, ISSUER_A, &client_a_id);
        assert_eq!(logout_claims["sid"], SID_A2);
        assert_eq!(logout_claims["sub"], "person-alice");
        assert_eq!(
            logout_claims["events"]["http://schemas.openid.net/event/backchannel-logout"],
            json!({})
        );
        assert!(logout_claims["exp"].as_u64().is_some());

        // Back-Channel 发送失败保留持久任务并安排重试，恢复后再次送达。
        let now = now_seconds();
        database
            .execute_unprepared(&format!(
                "INSERT INTO backchannel_tasks \
             (id, issuer, client_id, sid, person_id, logout_token, uri, attempts, \
              next_attempt_at, delivered_at, last_error) \
             VALUES ('bc-retry-test', '{ISSUER_A}', '{client_a_id}', 'sid-retry', \
                     'person-alice', 'retry-logout-token', \
                     'http://127.0.0.1:1/backchannel', 0, {now}, NULL, NULL)"
            ))
            .await
            .unwrap();
        state.maintenance_once().await.unwrap();
        let failed = database
            .query_one_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT delivered_at, attempts, next_attempt_at, last_error \
             FROM backchannel_tasks WHERE id = 'bc-retry-test'",
                Vec::new(),
            ))
            .await
            .unwrap()
            .unwrap();
        assert!(
            failed
                .try_get::<Option<i64>>("", "delivered_at")
                .unwrap()
                .is_none()
        );
        assert_eq!(failed.try_get::<i64>("", "attempts").unwrap(), 1);
        assert!(failed.try_get::<i64>("", "next_attempt_at").unwrap() > now);
        assert!(
            failed
                .try_get::<Option<String>>("", "last_error")
                .unwrap()
                .is_some()
        );
        assert_eq!(
            backchannel_audit_count(&database, "backchannel.failed", "sid-retry").await,
            1
        );
        let second_before = now_seconds();
        database
            .execute_unprepared(
                "UPDATE backchannel_tasks SET next_attempt_at = 0 \
                 WHERE id = 'bc-retry-test'",
            )
            .await
            .unwrap();
        state.maintenance_once().await.unwrap();
        let second_after = now_seconds();
        let retried = database
            .query_one_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT attempts, next_attempt_at FROM backchannel_tasks \
                 WHERE id = 'bc-retry-test'",
                Vec::new(),
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(retried.try_get::<i64>("", "attempts").unwrap(), 2);
        let retried_next = retried.try_get::<i64>("", "next_attempt_at").unwrap();
        assert!(
            retried_next >= second_before + 10,
            "expected 10-second retry delay, got {retried_next} - {second_before}"
        );
        assert!(retried_next <= second_after + 10);
        assert_eq!(
            backchannel_audit_count(&database, "backchannel.failed", "sid-retry").await,
            1,
            "retry failures must not append duplicate audit events"
        );
        database
            .execute_unprepared(&format!(
                "UPDATE backchannel_tasks SET next_attempt_at = 0, \
                 uri = '{rp_url}/backchannel' WHERE id = 'bc-retry-test'"
            ))
            .await
            .unwrap();
        state.maintenance_once().await.unwrap();
        let delivered = database
            .query_one_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT delivered_at, attempts, last_error \
             FROM backchannel_tasks WHERE id = 'bc-retry-test'",
                Vec::new(),
            ))
            .await
            .unwrap()
            .unwrap();
        assert!(
            delivered
                .try_get::<Option<i64>>("", "delivered_at")
                .unwrap()
                .is_some()
        );
        assert_eq!(delivered.try_get::<i64>("", "attempts").unwrap(), 3);
        assert!(
            delivered
                .try_get::<Option<String>>("", "last_error")
                .unwrap()
                .is_none()
        );
        assert!(
            backchannel_received
                .lock()
                .unwrap()
                .iter()
                .any(|token| token == "retry-logout-token")
        );
        assert_eq!(
            backchannel_audit_count(&database, "backchannel.delivered", "sid-retry").await,
            1
        );

        // 重试间隔封顶 1 小时，且既有失败任务的重试不重复写失败审计。
        let cap_before = now_seconds();
        database
            .execute_unprepared(&format!(
                "INSERT INTO backchannel_tasks \
                 (id, issuer, client_id, sid, person_id, logout_token, uri, attempts, \
                  next_attempt_at, delivered_at, last_error) \
                 VALUES ('bc-backoff-cap', '{ISSUER_A}', '{client_a_id}', \
                         'sid-backoff-cap', 'person-alice', 'cap-logout-token', \
                         'http://127.0.0.1:1/backchannel', 10, {cap_before}, NULL, 'http 503')"
            ))
            .await
            .unwrap();
        state.maintenance_once().await.unwrap();
        let cap_after = now_seconds();
        let capped = database
            .query_one_raw(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT attempts, next_attempt_at FROM backchannel_tasks \
                 WHERE id = 'bc-backoff-cap'",
                Vec::new(),
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(capped.try_get::<i64>("", "attempts").unwrap(), 11);
        let capped_next = capped.try_get::<i64>("", "next_attempt_at").unwrap();
        assert!(
            capped_next >= cap_before + 3600,
            "expected retry delay to cap at 3600 seconds, got {} - {cap_before}",
            capped_next - cap_before
        );
        assert!(capped_next <= cap_after + 3600);
        assert_eq!(
            backchannel_audit_count(&database, "backchannel.failed", "sid-backoff-cap").await,
            0
        );
        database
            .execute_unprepared(
                "UPDATE backchannel_tasks SET delivered_at = 1 \
                 WHERE id = 'bc-backoff-cap'",
            )
            .await
            .unwrap();
    }
}

async fn backchannel_audit_count(
    database: &sea_orm::DatabaseConnection,
    action: &str,
    target: &str,
) -> i64 {
    database
        .query_one_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT COUNT(*) AS count FROM audit_events WHERE action = $1 AND target = $2",
            vec![action.into(), target.into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "count")
        .unwrap()
}
