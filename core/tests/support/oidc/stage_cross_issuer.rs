use super::*;

impl Flow {
    pub(super) async fn stage_cross_issuer(&mut self) {
        let state = self.state.clone();
        let authorize_a = self.authorize_a.clone();
        let code_verifier = self.code_verifier.clone();
        let client_b_id = self.client_b_id.clone();
        let client_b_secret = self.client_b_secret.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        let core_state = self.core_state.clone();
        // 跨 issuer 兑换和跨 issuer Token 使用均失败。
        let (_, headers, _) = send_raw(
            &state,
            "GET",
            &authorize_a,
            &session_headers(PORTAL_KEY_A, SESSION_A),
            Vec::new(),
            None,
        )
        .await;
        let location = headers.get(header::LOCATION).unwrap().to_str().unwrap();
        let code = query_param(location, "code").unwrap();
        let (status, _, _) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_B.to_string()),
                ("authorization", basic_auth(&client_b_id, &client_b_secret)),
            ],
            &[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", "https://rp.example/cb"),
                ("code_verifier", code_verifier.as_str()),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // 安全版本变化后 UserInfo 与 refresh 立即失败。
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
        let version1_access = token_json["access_token"].as_str().unwrap().to_string();
        let version1_refresh = token_json["refresh_token"].as_str().unwrap().to_string();
        core_state.snapshot.lock().unwrap().security_version = 2;
        let (status, _, _) = send_raw(
            &state,
            "GET",
            "/oauth2/userinfo",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", format!("Bearer {version1_access}")),
            ],
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _, _) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", version1_refresh.as_str()),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}
