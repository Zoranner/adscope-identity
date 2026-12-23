#[path = "support/oidc/mod.rs"]
mod support;

#[tokio::test]
#[ignore = "requires ADSCOPE_TEST_POSTGRES_URL pointing at a disposable PostgreSQL database"]
async fn oidc_protocol_flow_covers_authorization_tokens_revocation_logout_and_keys() {
    support::run_flow().await;
}
