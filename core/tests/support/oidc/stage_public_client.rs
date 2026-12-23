use super::*;

impl Flow {
    pub(super) async fn stage_public_client(&mut self) {
        let state = self.state.clone();
        let public_client_id = self.public_client_id.clone();
        // 公共客户端 + PKCE 错误与未登记 redirect URI。
        let public_verifier = "b".repeat(64);
        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        serializer
            .append_pair("response_type", "code")
            .append_pair("client_id", &public_client_id)
            .append_pair("redirect_uri", "http://127.0.0.1:41000/cb")
            .append_pair("scope", "openid profile")
            .append_pair("state", "public-state")
            .append_pair("code_challenge", &pkce_challenge(&public_verifier))
            .append_pair("code_challenge_method", "S256");
        let public_query = serializer.finish();
        let public_authorize = format!("/oauth2/authorize?{public_query}");
        let (status, headers, _) = send_raw(
            &state,
            "GET",
            &public_authorize,
            &session_headers(PORTAL_KEY_A, SESSION_A),
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let location = headers.get(header::LOCATION).unwrap().to_str().unwrap();
        let request_id = query_param(location, "request_id").unwrap();
        let (status, _, context) = send_json(
            &state,
            "GET",
            &format!("/api/oauth2/authorize/context?request_id={request_id}"),
            &session_headers(PORTAL_KEY_A, SESSION_A),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let csrf = context["csrf_token"].as_str().unwrap().to_string();
        let (_, headers, _) = send_form(
            &state,
            "/oauth2/authorize",
            &session_headers(PORTAL_KEY_A, SESSION_A),
            &[
                ("request_id", request_id.as_str()),
                ("csrf_token", csrf.as_str()),
                ("decision", "approve"),
            ],
        )
        .await;
        let location = headers.get(header::LOCATION).unwrap().to_str().unwrap();
        let public_code = query_param(location, "code").unwrap();
        let (status, _, _) = send_form(
            &state,
            "/oauth2/token",
            &[("x-adscope-workload-key", PORTAL_KEY_A.to_string())],
            &[
                ("grant_type", "authorization_code"),
                ("client_id", public_client_id.as_str()),
                ("code", public_code.as_str()),
                ("redirect_uri", "http://127.0.0.1:41000/cb"),
                (
                    "code_verifier",
                    "wrong-verifier-wrong-verifier-wrong-verifier-wrong",
                ),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let bad_redirect = public_query.replace(
            "http%3A%2F%2F127.0.0.1%3A41000%2Fcb",
            "https%3A%2F%2Fevil.example%2Fcb",
        );
        let (status, _, _) = send_raw(
            &state,
            "GET",
            &format!("/oauth2/authorize?{bad_redirect}"),
            &session_headers(PORTAL_KEY_A, SESSION_A),
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}
