use super::*;

impl Flow {
    pub(super) async fn stage_clients(&mut self) {
        let state = self.state.clone();
        let database = self.database.clone();
        let rp_url = self.rp_url.clone();
        // Discovery 与 JWKS 按 issuer 隔离。
        let (status, _, discovery_a) = send_json(
            &state,
            "GET",
            "/.well-known/openid-configuration",
            &portal_headers(PORTAL_KEY_A),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(discovery_a["issuer"], ISSUER_A);
        assert_eq!(
            discovery_a["token_endpoint"],
            format!("{ISSUER_A}/oauth2/token")
        );
        assert_eq!(discovery_a["backchannel_logout_supported"], true);
        assert_eq!(discovery_a["backchannel_logout_session_supported"], true);
        let (status, _, jwks_a) = send_json(
            &state,
            "GET",
            "/.well-known/jwks.json",
            &portal_headers(PORTAL_KEY_A),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let kid_a = jwks_a["keys"][0]["kid"].as_str().unwrap().to_string();
        let (_, _, jwks_b) = send_json(
            &state,
            "GET",
            "/.well-known/jwks.json",
            &portal_headers(PORTAL_KEY_B),
            None,
        )
        .await;
        assert_ne!(kid_a, jwks_b["keys"][0]["kid"]);

        // 创建应用与 issuer 客户端。
        let (status, _, application) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/applications",
            &admin_headers(),
            Some(json!({ "name": "测试应用" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let application_id = application["application"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        let create_client = |issuer: &str, client_type: &str, name: &str, redirect_uri: &str| {
            json!({
                "issuer": issuer,
                "application_id": application_id,
                "name": name,
                "client_type": client_type,
                "redirect_uris": [redirect_uri],
                "post_logout_redirect_uris": ["https://rp.example/logout"],
                "allowed_scopes": ["openid", "profile", "email", "groups", "offline_access"],
                "allowed_resources": ["https://api.example"],
                "allowed_groups": ["group-a"],
                "allow_refresh": true,
                "can_introspect": false,
                "trust_level": "standard",
                "enabled": true
            })
        };

        let (status, _, client_a_response) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/clients",
            &admin_headers(),
            Some(create_client(
                ISSUER_A,
                "confidential",
                "Web A",
                "https://rp.example/cb",
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let client_a_id = client_a_response["client"]["client_id"]
            .as_str()
            .unwrap()
            .to_string();
        let client_a_row_id = client_a_response["client"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let client_a_secret = client_a_response["client_secret"]
            .as_str()
            .unwrap()
            .to_string();
        database
            .execute_unprepared(&format!(
                "UPDATE issuer_clients SET backchannel_logout_uri = '{rp_url}/backchannel' \
             WHERE issuer = '{ISSUER_A}' AND client_id = '{client_a_id}'"
            ))
            .await
            .unwrap();

        let (status, _, public_client) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/clients",
            &admin_headers(),
            Some(create_client(
                ISSUER_A,
                "public",
                "Desktop A",
                "http://127.0.0.1:41000/cb",
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let public_client_id = public_client["client"]["client_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(public_client["client_secret"].is_null());

        let (status, _, rs_response) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/clients",
            &admin_headers(),
            Some(json!({
                "issuer": ISSUER_A,
                "application_id": application_id,
                "name": "Resource Server",
                "client_type": "confidential",
                "redirect_uris": ["https://rs.example/cb"],
                "allowed_scopes": ["openid"],
                "allowed_resources": ["https://api.example"],
                "allow_refresh": false,
                "can_introspect": true,
                "trust_level": "standard",
                "enabled": true
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let rs_client_id = rs_response["client"]["client_id"]
            .as_str()
            .unwrap()
            .to_string();
        let rs_secret = rs_response["client_secret"].as_str().unwrap().to_string();

        let (status, _, client_b_response) = send_json(
            &state,
            "POST",
            "/api/admin/oidc/clients",
            &admin_headers(),
            Some(create_client(
                ISSUER_B,
                "confidential",
                "Web B",
                "https://rp.example/cb",
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let client_b_id = client_b_response["client"]["client_id"]
            .as_str()
            .unwrap()
            .to_string();
        let client_b_secret = client_b_response["client_secret"]
            .as_str()
            .unwrap()
            .to_string();

        self.jwks_a = jwks_a;
        self.client_a_id = client_a_id;
        self.client_a_row_id = client_a_row_id;
        self.client_a_secret = client_a_secret;
        self.public_client_id = public_client_id;
        self.rs_client_id = rs_client_id;
        self.rs_secret = rs_secret;
        self.client_b_id = client_b_id;
        self.client_b_secret = client_b_secret;
    }
}
