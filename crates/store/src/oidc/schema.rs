use sea_orm::{ConnectionTrait, DatabaseConnection};

pub(super) const SCHEMA: &[&str] = &[
    r#"
CREATE TABLE IF NOT EXISTS applications (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    created_at BIGINT NOT NULL
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS issuer_clients (
    id TEXT PRIMARY KEY NOT NULL,
    issuer TEXT NOT NULL,
    application_id TEXT NULL,
    client_id TEXT NOT NULL,
    name TEXT NOT NULL,
    client_type TEXT NOT NULL,
    redirect_uris TEXT NOT NULL,
    post_logout_redirect_uris TEXT NOT NULL,
    backchannel_logout_uri TEXT NULL,
    allowed_scopes TEXT NOT NULL,
    allowed_resources TEXT NOT NULL,
    allowed_groups TEXT NOT NULL DEFAULT '[]',
    allow_refresh BOOLEAN NOT NULL,
    can_introspect BOOLEAN NOT NULL,
    trust_level TEXT NOT NULL,
    trust_version BIGINT NOT NULL,
    enabled BOOLEAN NOT NULL,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    UNIQUE (issuer, client_id)
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS client_secrets (
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    secret_hash TEXT NOT NULL,
    state TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    retired_at BIGINT NULL,
    PRIMARY KEY (issuer, client_id, secret_hash)
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS consents (
    issuer TEXT NOT NULL,
    person_id TEXT NOT NULL,
    client_id TEXT NOT NULL,
    scopes TEXT NOT NULL,
    trust_version BIGINT NOT NULL,
    granted_at BIGINT NOT NULL,
    revoked_at BIGINT NULL,
    PRIMARY KEY (issuer, person_id, client_id)
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS authorization_requests (
    request_id TEXT PRIMARY KEY NOT NULL,
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    redirect_uri TEXT NOT NULL,
    scopes TEXT NOT NULL,
    state TEXT NOT NULL,
    nonce TEXT NULL,
    code_challenge TEXT NOT NULL,
    resource TEXT NOT NULL,
    prompt TEXT NULL,
    max_age BIGINT NULL,
    acr_values TEXT NULL,
    session_sid TEXT NOT NULL,
    person_id TEXT NOT NULL,
    csrf_token TEXT NOT NULL,
    expires_at BIGINT NOT NULL,
    used_at BIGINT NULL,
    created_at BIGINT NOT NULL
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS authorization_codes (
    code_hash TEXT PRIMARY KEY NOT NULL,
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    person_id TEXT NOT NULL,
    session_sid TEXT NOT NULL,
    redirect_uri TEXT NOT NULL,
    scopes TEXT NOT NULL,
    nonce TEXT NULL,
    code_challenge TEXT NOT NULL,
    resource TEXT NOT NULL,
    auth_time BIGINT NOT NULL,
    acr TEXT NOT NULL,
    amr TEXT NOT NULL,
    security_version BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    used_at BIGINT NULL,
    created_at BIGINT NOT NULL
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS grants (
    grant_id TEXT PRIMARY KEY NOT NULL,
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    person_id TEXT NOT NULL,
    session_sid TEXT NOT NULL,
    scopes TEXT NOT NULL,
    resource TEXT NOT NULL,
    security_version BIGINT NOT NULL,
    source_code_hash TEXT NULL,
    auth_time BIGINT NOT NULL,
    acr TEXT NOT NULL,
    amr TEXT NOT NULL,
    nonce TEXT NULL,
    created_at BIGINT NOT NULL,
    revoked_at BIGINT NULL
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS refresh_tokens (
    token_hash TEXT PRIMARY KEY NOT NULL,
    grant_id TEXT NOT NULL,
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    state TEXT NOT NULL,
    issued_at BIGINT NOT NULL,
    idle_expires_at BIGINT NOT NULL,
    absolute_expires_at BIGINT NOT NULL,
    used_at BIGINT NULL,
    replaced_by TEXT NULL
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS access_tokens (
    jti TEXT PRIMARY KEY NOT NULL,
    grant_id TEXT NOT NULL,
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    person_id TEXT NOT NULL,
    scope TEXT NOT NULL,
    audience TEXT NOT NULL,
    issued_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    revoked_at BIGINT NULL
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS issuer_signing_keys (
    issuer TEXT NOT NULL,
    kid TEXT NOT NULL,
    state TEXT NOT NULL,
    public_jwk TEXT NOT NULL,
    private_key_ciphertext TEXT NOT NULL,
    root_key_id TEXT NOT NULL DEFAULT '',
    created_at BIGINT NOT NULL,
    activated_at BIGINT NULL,
    retired_at BIGINT NULL,
    revoked_at BIGINT NULL,
    PRIMARY KEY (issuer, kid)
)
"#,
    r#"
CREATE TABLE IF NOT EXISTS backchannel_tasks (
    id TEXT PRIMARY KEY NOT NULL,
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    sid TEXT NOT NULL,
    person_id TEXT NOT NULL,
    logout_token TEXT NOT NULL,
    uri TEXT NOT NULL,
    attempts BIGINT NOT NULL,
    next_attempt_at BIGINT NOT NULL,
    delivered_at BIGINT NULL,
    last_error TEXT NULL
)
"#,
    r#"
CREATE UNIQUE INDEX IF NOT EXISTS issuer_signing_keys_one_active
    ON issuer_signing_keys (issuer) WHERE state = 'active'
"#,
    r#"
CREATE UNIQUE INDEX IF NOT EXISTS backchannel_tasks_one_per_session_client
    ON backchannel_tasks (issuer, client_id, sid)
"#,
    r#"
CREATE UNIQUE INDEX IF NOT EXISTS client_secrets_one_current
    ON client_secrets (issuer, client_id) WHERE state = 'current'
"#,
    r#"
CREATE UNIQUE INDEX IF NOT EXISTS client_secrets_one_next
    ON client_secrets (issuer, client_id) WHERE state = 'next'
"#,
    r#"
CREATE TABLE IF NOT EXISTS rate_limits (
    limit_key TEXT PRIMARY KEY NOT NULL,
    window_started_at BIGINT NOT NULL,
    request_count BIGINT NOT NULL
)
"#,
];

pub(crate) async fn initialize(db: &DatabaseConnection) -> anyhow::Result<()> {
    for statement in SCHEMA {
        db.execute_unprepared(statement).await?;
    }
    Ok(())
}
