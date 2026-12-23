use super::*;

impl Flow {
    pub(super) async fn stage_introspection(&mut self) {
        let state = self.state.clone();
        let rs_client_id = self.rs_client_id.clone();
        let rs_secret = self.rs_secret.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        let authorize_a = self.authorize_a.clone();
        let code_verifier = self.code_verifier.clone();
        // Introspection：只允许资源服务查询面向自己的 audience。
        let challenge = pkce_challenge(&code_verifier);
        let authorize_resource = authorize_path(
            &client_a_id,
            "openid profile offline_access",
            Some("https://api.example"),
            "nonce-resource",
            &challenge,
        );
        let (_, headers, _) = send_raw(
            &state,
            "GET",
            &authorize_resource,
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
        let resource_access = token_json["access_token"].as_str().unwrap().to_string();
        let resource_refresh = token_json["refresh_token"].as_str().unwrap().to_string();

        let (status, _, introspected) = send_form(
            &state,
            "/oauth2/introspect",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&rs_client_id, &rs_secret)),
            ],
            &[("token", resource_access.as_str())],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let introspected: Value = serde_json::from_slice(&introspected).unwrap();
        assert_eq!(introspected["active"], true);
        assert_eq!(introspected["aud"], "https://api.example");

        let (status, _, introspected_refresh) = send_form(
            &state,
            "/oauth2/introspect",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&rs_client_id, &rs_secret)),
            ],
            &[("token", resource_refresh.as_str())],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let introspected_refresh: Value = serde_json::from_slice(&introspected_refresh).unwrap();
        assert_eq!(introspected_refresh["active"], true);

        // 撤销 access token 后 introspection 立即为 inactive。
        let (status, _, _) = send_form(
            &state,
            "/oauth2/revoke",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&client_a_id, &client_a_secret)),
            ],
            &[("token", resource_access.as_str())],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (_, _, introspected) = send_form(
            &state,
            "/oauth2/introspect",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&rs_client_id, &rs_secret)),
            ],
            &[("token", resource_access.as_str())],
        )
        .await;
        let introspected: Value = serde_json::from_slice(&introspected).unwrap();
        assert_eq!(introspected["active"], false);

        // 默认 userinfo audience 的 Token 不允许由该资源服务 introspect。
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
        let userinfo_access = token_json["access_token"].as_str().unwrap().to_string();
        let (status, _, _) = send_form(
            &state,
            "/oauth2/introspect",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&rs_client_id, &rs_secret)),
            ],
            &[("token", userinfo_access.as_str())],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _, _) = send_form(
            &state,
            "/oauth2/introspect",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", basic_auth(&rs_client_id, &rs_secret)),
            ],
            &[("token", "not-a-valid-token")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
}
