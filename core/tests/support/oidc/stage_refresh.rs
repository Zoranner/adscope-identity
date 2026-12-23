use super::*;

impl Flow {
    pub(super) async fn stage_refresh(&mut self) {
        let state = self.state.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        let authorize_a = self.authorize_a.clone();
        let code_verifier = self.code_verifier.clone();
        // 刷新轮换与复用检测。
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
        let refresh_token = token_json["refresh_token"].as_str().unwrap().to_string();

        let (status, _, refreshed_response) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let refreshed: Value = serde_json::from_slice(&refreshed_response).unwrap();
        let new_refresh = refreshed["refresh_token"].as_str().unwrap().to_string();
        assert_ne!(new_refresh, refresh_token);
        let new_access = refreshed["access_token"].as_str().unwrap().to_string();

        let (status, _, _) = send_form(
            &state,
            "/oauth2/token",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _, _) = send_raw(
            &state,
            "GET",
            "/oauth2/userinfo",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", format!("Bearer {new_access}")),
            ],
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
