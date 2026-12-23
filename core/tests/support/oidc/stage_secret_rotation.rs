use super::*;

impl Flow {
    pub(super) async fn stage_secret_rotation(&mut self) {
        let state = self.state.clone();
        let client_a_row_id = self.client_a_row_id.clone();
        let client_a_id = self.client_a_id.clone();
        let client_a_secret = self.client_a_secret.clone();
        let code_verifier = self.code_verifier.clone();
        // 客户端秘密轮换：current 与 next 并行，退役 next 后旧秘密立即失效。
        let (status, _, rotated) = send_json(
            &state,
            "POST",
            &format!("/api/admin/oidc/clients/{client_a_row_id}/rotate-secret"),
            &admin_headers(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let rotated_secret = rotated["client_secret"].as_str().unwrap().to_string();
        let status =
            invalid_code_exchange_status(&state, &client_a_id, &client_a_secret, &code_verifier)
                .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let status =
            invalid_code_exchange_status(&state, &client_a_id, &rotated_secret, &code_verifier)
                .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _, _) = send_json(
            &state,
            "POST",
            &format!("/api/admin/oidc/clients/{client_a_row_id}/retire-next-secret"),
            &admin_headers(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let status =
            invalid_code_exchange_status(&state, &client_a_id, &client_a_secret, &code_verifier)
                .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let status =
            invalid_code_exchange_status(&state, &client_a_id, &rotated_secret, &code_verifier)
                .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}
