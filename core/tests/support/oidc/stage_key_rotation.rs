use super::*;

impl Flow {
    pub(super) async fn stage_key_rotation(&mut self) {
        let state = self.state.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        let authorize_a = self.authorize_a.clone();
        let code_verifier = self.code_verifier.clone();
        // 密钥轮换：预发布、等待、激活、紧急撤销。
        let (status, _, pending_key) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/keys/rotate",
            &admin_headers(),
            Some(json!({ "issuer": ISSUER_A })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let pending_kid = pending_key["key"]["kid"].as_str().unwrap().to_string();
        let (_, _, jwks) = send_json(
            &state,
            "GET",
            "/.well-known/jwks.json",
            &portal_headers(PORTAL_KEY_A),
            None,
        )
        .await;
        assert_eq!(jwks["keys"].as_array().unwrap().len(), 2);
        let (status, _, _) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/keys/action",
            &admin_headers(),
            Some(json!({ "issuer": ISSUER_A, "kid": pending_kid, "action": "activate" })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        tokio::time::sleep(std::time::Duration::from_millis(3_200)).await;
        let (status, _, _) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/keys/action",
            &admin_headers(),
            Some(json!({ "issuer": ISSUER_A, "kid": pending_kid, "action": "activate" })),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        let (_, headers, _) = send_raw(
            &state,
            "GET",
            &authorize_a,
            &session_headers(PORTAL_KEY_A, SESSION_A3),
            Vec::new(),
            None,
        )
        .await;
        let location = headers.get(header::LOCATION).unwrap().to_str().unwrap();
        let code = query_param(location, "code").unwrap();
        let (_, _, old_key_token_response) = send_form(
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
        let token_json: Value = serde_json::from_slice(&old_key_token_response).unwrap();
        let old_key_access = token_json["access_token"].as_str().unwrap().to_string();
        assert_eq!(
            decode_header(&old_key_access).unwrap().kid.as_deref(),
            Some(pending_kid.as_str())
        );

        let (status, _, _) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/keys/action",
            &admin_headers(),
            Some(json!({ "issuer": ISSUER_A, "kid": pending_kid, "action": "revoke" })),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _, _) = send_raw(
            &state,
            "GET",
            "/oauth2/userinfo",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("authorization", format!("Bearer {old_key_access}")),
            ],
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
