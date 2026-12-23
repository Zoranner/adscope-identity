use super::*;

impl Flow {
    pub(super) async fn stage_rollover(&mut self) {
        let database_url = self.database_url.clone();
        let store = self.store.clone();
        let core = self.core.clone();
        let session = self.session.clone();
        let authorize_a = self.authorize_a.clone();
        // 客户端/IP 限流使用独立的低阈值配置验证。
        let mut limited_config = test_config(database_url.clone());
        limited_config.rate_limit_per_ip_per_minute = 10;
        let limited_state =
            build_state(store.clone(), limited_config, core.clone(), session.clone()).await;
        for index in 0..10 {
            let (status, _, _) = send_json(
                &limited_state,
                "GET",
                "/oauth2/authorize",
                &[
                    ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                    ("x-adscope-client-ip", "203.0.113.9".to_string()),
                ],
                None,
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "request {index}");
        }
        let (status, _, _) = send_json(
            &limited_state,
            "GET",
            "/oauth2/authorize",
            &[
                ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
                ("x-adscope-client-ip", "203.0.113.9".to_string()),
            ],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

        // 依赖的 Core 不可用时，授权流程失败关闭，不在本地继续签发。
        let unavailable_core: Arc<dyn IdentityApi> = Arc::new(UnavailableCore);
        let unavailable_core_state = build_state(
            store.clone(),
            test_config(database_url.clone()),
            unavailable_core,
            session.clone(),
        )
        .await;
        let (status, _, _) = send_raw(
            &unavailable_core_state,
            "GET",
            &authorize_a,
            &session_headers(PORTAL_KEY_A, SESSION_A3),
            Vec::new(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

        // 根密钥轮换：新主密钥 + 旧密钥可解密，重加密后仅新主密钥可启动。
        let mut wrong_root_config = test_config(database_url.clone());
        wrong_root_config.root_key = [8_u8; 32];
        wrong_root_config.root_key_id = root_id(&wrong_root_config.root_key);
        let wrong_root_state = build_state(
            store.clone(),
            wrong_root_config,
            core.clone(),
            session.clone(),
        )
        .await;
        assert!(wrong_root_state.initialize_keys().await.is_err());

        let old_root = [7_u8; 32];
        let new_root = [9_u8; 32];
        let mut rollover = test_config(database_url.clone());
        rollover.root_key = new_root;
        rollover.root_key_id = root_id(&new_root);
        rollover.previous_root_key = Some(old_root);
        rollover.previous_root_key_id = Some(root_id(&old_root));
        let rollover_state =
            build_state(store.clone(), rollover, core.clone(), session.clone()).await;
        rollover_state.initialize_keys().await.unwrap();
        let (status, _, _) = send_json(
            &rollover_state,
            "POST",
            "/api/admin/oidc/keys/reencrypt",
            &admin_headers(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let mut only_new = test_config(database_url);
        only_new.root_key = new_root;
        only_new.root_key_id = root_id(&new_root);
        let final_state = build_state(store, only_new, core.clone(), session.clone()).await;
        final_state.initialize_keys().await.unwrap();

        let _ = self._rp_shutdown.take();
    }
}
