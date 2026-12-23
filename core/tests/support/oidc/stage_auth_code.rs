use super::*;

impl Flow {
    pub(super) async fn stage_auth_code(&mut self) {
        let state = self.state.clone();
        let replica_state = self.replica_state.clone();
        let jwks_a = self.jwks_a.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        // 授权码 + PKCE：首次需要同意，随后签发授权码。
        let code_verifier = "a".repeat(64);
        let challenge = pkce_challenge(&code_verifier);

        let authorize_a = authorize_path(
            &client_a_id,
            "openid profile email groups offline_access",
            None,
            "nonce-1",
            &challenge,
        );
        let (status, headers, _) = send_raw(
            &state,
            "GET",
            &authorize_a,
            &session_headers(PORTAL_KEY_A, SESSION_A),
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let location = headers
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(location.starts_with("/authorize?request_id="));
        let request_id = query_param(&location, "request_id").unwrap();

        let context_path = format!("/api/oauth2/authorize/context?request_id={request_id}");
        let (status, _, context) = send_json(
            &state,
            "GET",
            &context_path,
            &session_headers(PORTAL_KEY_A, SESSION_A),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(context["client_name"], "Web A");
        assert_eq!(context["claims"]["groups"], json!(["group-a"]));
        let approval_csrf = context["csrf_token"].as_str().unwrap().to_string();

        let (status, headers, _) = send_form(
            &state,
            "/oauth2/authorize",
            &session_headers(PORTAL_KEY_A, SESSION_A),
            &[
                ("request_id", request_id.as_str()),
                ("csrf_token", approval_csrf.as_str()),
                ("decision", "approve"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let location = headers
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(location.starts_with("https://rp.example/cb?"));
        let code = query_param(&location, "code").unwrap();
        assert_eq!(query_param(&location, "state").as_deref(), Some("state-1"));

        // 非法 PKCE 兑换失败且授权码不能重放。
        let (status, _, _) = send_form(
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
                (
                    "code_verifier",
                    "wrong-verifier-wrong-verifier-wrong-verifier-wrong",
                ),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // 重新发起授权（已有同意，直接签发授权码）。
        let (status, headers, _) = send_raw(
            &state,
            "GET",
            &authorize_a,
            &session_headers(PORTAL_KEY_A, SESSION_A),
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let location = headers.get(header::LOCATION).unwrap().to_str().unwrap();
        let code = query_param(location, "code").unwrap();

        let (status, _, token_response) = send_form(
            &replica_state,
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
        assert_eq!(status, StatusCode::OK);
        let token_json: Value = serde_json::from_slice(&token_response).unwrap();
        let access_token = token_json["access_token"].as_str().unwrap().to_string();
        let id_token = token_json["id_token"].as_str().unwrap().to_string();
        assert!(token_json["refresh_token"].is_string());
        assert_eq!(token_json["token_type"], "Bearer");
        assert_eq!(
            token_json["scope"],
            "openid profile email groups offline_access"
        );

        let id_claims = verify_jwt(&id_token, &jwks_a, ISSUER_A, &client_a_id);
        assert_eq!(id_claims["sub"], "person-alice");
        assert_eq!(id_claims["nonce"], "nonce-1");
        assert_eq!(id_claims["acr"], "pwd");
        assert_eq!(id_claims["sid"], SID_A);
        assert_eq!(id_claims["groups"], json!(["group-a"]));
        let access_claims = verify_jwt(
            &access_token,
            &jwks_a,
            ISSUER_A,
            &format!("{ISSUER_A}/oauth2/userinfo"),
        );
        assert_eq!(access_claims["sub"], "person-alice");
        assert_eq!(access_claims["client_id"], client_a_id);
        assert_eq!(access_claims["sid"], SID_A);

        // UserInfo GET 与 POST。
        let bearer = format!("Bearer {access_token}");
        for method in ["GET", "POST"] {
            let (status, _, body) = send_raw(
                &state,
                method,
                "/oauth2/userinfo",
                &[
                    ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                    ("authorization", bearer.clone()),
                ],
                Vec::new(),
                Some("application/x-www-form-urlencoded"),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{method}");
            let userinfo: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(userinfo["sub"], "person-alice");
            assert_eq!(userinfo["preferred_username"], "alice");
            assert_eq!(userinfo["email"], "alice@example.com");
            assert_eq!(userinfo["groups"], json!(["group-a"]));
        }

        // 授权码重放撤销已签发 Token。
        let (status, _, _) = send_form(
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
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _, body) = send_raw(
            &state,
            "GET",
            "/oauth2/userinfo",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", bearer.clone()),
            ],
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let error: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(error["error"], "invalid_token");

        self.code_verifier = code_verifier;
        self.authorize_a = authorize_a;
    }
}
