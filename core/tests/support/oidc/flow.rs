use super::*;

pub(crate) struct Flow {
    pub(crate) database_url: String,
    pub(crate) store: OidcStore,
    pub(crate) database: sea_orm::DatabaseConnection,
    pub(crate) core_state: CoreState,
    pub(crate) session_state: SessionState,
    pub(crate) backchannel_received: Arc<Mutex<Vec<String>>>,
    pub(crate) _rp_shutdown: Option<oneshot::Sender<()>>,
    pub(crate) rp_url: String,
    pub(crate) core: Arc<dyn IdentityApi>,
    pub(crate) session: Arc<dyn SessionApi>,
    pub(crate) state: AppState,
    pub(crate) replica_state: AppState,
    pub(crate) jwks_a: Value,
    pub(crate) client_a_id: String,
    pub(crate) client_a_row_id: String,
    pub(crate) client_a_secret: String,
    pub(crate) public_client_id: String,
    pub(crate) rs_client_id: String,
    pub(crate) rs_secret: String,
    pub(crate) client_b_id: String,
    pub(crate) client_b_secret: String,
    pub(crate) code_verifier: String,
    pub(crate) authorize_a: String,
}

impl Flow {
    pub(crate) async fn setup() -> Self {
        let database_url = std::env::var("ADSCOPE_TEST_POSTGRES_URL").unwrap();
        let store = OidcStore::connect(&database_url).await.unwrap();
        store.initialize_schema().await.unwrap();
        store.initialize_schema().await.unwrap();
        let database = sea_orm::Database::connect(&database_url).await.unwrap();
        database
            .execute_unprepared(
                "TRUNCATE applications, issuer_clients, client_secrets, consents, \
             authorization_requests, authorization_codes, grants, refresh_tokens, \
             access_tokens, issuer_signing_keys, backchannel_tasks, audit_events, rate_limits \
             CASCADE",
            )
            .await
            .unwrap();

        let core_state = CoreState {
            snapshot: Arc::new(Mutex::new(PersonSecuritySnapshot {
                person_id: "person-alice".to_string(),
                exists: true,
                active: true,
                security_version: 1,
                username: Some("alice".to_string()),
                display_name: Some("Alice".to_string()),
                email: Some("alice@example.com".to_string()),
                mobile: None,
                telephone: None,
                groups: vec!["group-a".to_string(), "group-b".to_string()],
            })),
        };
        let session_state = SessionState::default();
        let backchannel_received = Arc::new(Mutex::new(Vec::new()));
        let (rp_url, rp_shutdown) = start_rp(backchannel_received.clone()).await;

        let mut admin_session = session_context(
            ISSUER_A,
            ADMIN_SID,
            ADMIN_TOKEN,
            "person-admin",
            1,
            "webauthn",
        );
        admin_session.csrf_token = ADMIN_CSRF.to_string();
        session_state.insert(ADMIN_TOKEN, admin_session);
        session_state.insert(
            SESSION_A,
            session_context(ISSUER_A, SID_A, SESSION_A, "person-alice", 1, "pwd"),
        );
        session_state.insert(
            SESSION_A2,
            session_context(ISSUER_A, SID_A2, SESSION_A2, "person-alice", 2, "pwd"),
        );
        session_state.insert(
            SESSION_A3,
            session_context(ISSUER_A, SID_A3, SESSION_A3, "person-alice", 2, "pwd"),
        );
        session_state.insert(
            SESSION_B,
            session_context(ISSUER_B, SID_B, SESSION_B, "person-alice", 1, "pwd"),
        );

        let core: Arc<dyn IdentityApi> = Arc::new(core_state.clone());
        let session: Arc<dyn SessionApi> = Arc::new(session_state.clone());
        let state = build_state(
            store.clone(),
            test_config(database_url.clone()),
            core.clone(),
            session.clone(),
        )
        .await;
        state.initialize_keys().await.unwrap();
        let replica_state = build_state(
            store.clone(),
            test_config(database_url.clone()),
            core.clone(),
            session.clone(),
        )
        .await;
        Self {
            database_url,
            store,
            database,
            core_state,
            session_state,
            backchannel_received,
            _rp_shutdown: Some(rp_shutdown),
            rp_url,
            core,
            session,
            state,
            replica_state,
            jwks_a: Value::Null,
            client_a_id: String::new(),
            client_a_row_id: String::new(),
            client_a_secret: String::new(),
            public_client_id: String::new(),
            rs_client_id: String::new(),
            rs_secret: String::new(),
            client_b_id: String::new(),
            client_b_secret: String::new(),
            code_verifier: String::new(),
            authorize_a: String::new(),
        }
    }
}
