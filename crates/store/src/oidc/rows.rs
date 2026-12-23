use super::*;

pub fn client_allows_resource(client: &ClientRecord, issuer: &str, resource: &str) -> bool {
    resource == userinfo_audience(issuer)
        || client
            .allowed_resources
            .iter()
            .any(|allowed| allowed == resource)
}

pub(super) const CLIENT_SELECT: &str = "SELECT id, issuer, application_id, client_id, name, client_type, \
     redirect_uris, post_logout_redirect_uris, backchannel_logout_uri, allowed_scopes, \
     allowed_resources, allowed_groups, allow_refresh, can_introspect, trust_level, \
     trust_version, enabled, created_at, updated_at FROM issuer_clients";

pub(super) const KEY_SELECT: &str = "SELECT issuer, kid, state, public_jwk, private_key_ciphertext, \
     root_key_id, created_at, activated_at, retired_at, revoked_at FROM issuer_signing_keys";

pub(super) fn row_to_client(row: QueryResult) -> anyhow::Result<ClientRecord> {
    Ok(ClientRecord {
        id: row.try_get("", "id")?,
        issuer: row.try_get("", "issuer")?,
        application_id: row.try_get("", "application_id")?,
        client_id: row.try_get("", "client_id")?,
        name: row.try_get("", "name")?,
        client_type: row.try_get("", "client_type")?,
        redirect_uris: serde_json::from_str(&row.try_get::<String>("", "redirect_uris")?)?,
        post_logout_redirect_uris: serde_json::from_str(
            &row.try_get::<String>("", "post_logout_redirect_uris")?,
        )?,
        backchannel_logout_uri: row.try_get("", "backchannel_logout_uri")?,
        allowed_scopes: serde_json::from_str(&row.try_get::<String>("", "allowed_scopes")?)?,
        allowed_resources: serde_json::from_str(&row.try_get::<String>("", "allowed_resources")?)?,
        allowed_groups: serde_json::from_str(&row.try_get::<String>("", "allowed_groups")?)?,
        allow_refresh: row.try_get("", "allow_refresh")?,
        can_introspect: row.try_get("", "can_introspect")?,
        trust_level: row.try_get("", "trust_level")?,
        trust_version: row.try_get::<i64>("", "trust_version")?.max(0) as u64,
        enabled: row.try_get("", "enabled")?,
        created_at: row.try_get("", "created_at")?,
        updated_at: row.try_get("", "updated_at")?,
    })
}

pub(super) fn row_to_auth_request(row: QueryResult) -> anyhow::Result<AuthRequestRecord> {
    Ok(AuthRequestRecord {
        request_id: row.try_get("", "request_id")?,
        issuer: row.try_get("", "issuer")?,
        client_id: row.try_get("", "client_id")?,
        redirect_uri: row.try_get("", "redirect_uri")?,
        scopes: serde_json::from_str(&row.try_get::<String>("", "scopes")?)?,
        state: row.try_get("", "state")?,
        nonce: row.try_get("", "nonce")?,
        code_challenge: row.try_get("", "code_challenge")?,
        resource: row.try_get("", "resource")?,
        prompt: row.try_get("", "prompt")?,
        max_age: row.try_get("", "max_age")?,
        acr_values: row.try_get("", "acr_values")?,
        session_sid: row.try_get("", "session_sid")?,
        person_id: row.try_get("", "person_id")?,
        csrf_token: row.try_get("", "csrf_token")?,
        expires_at: row.try_get("", "expires_at")?,
        used_at: row.try_get("", "used_at")?,
        created_at: row.try_get("", "created_at")?,
    })
}

pub(super) fn row_to_code(row: QueryResult) -> anyhow::Result<AuthorizationCodeRecord> {
    Ok(AuthorizationCodeRecord {
        code_hash: row.try_get("", "code_hash")?,
        issuer: row.try_get("", "issuer")?,
        client_id: row.try_get("", "client_id")?,
        person_id: row.try_get("", "person_id")?,
        session_sid: row.try_get("", "session_sid")?,
        redirect_uri: row.try_get("", "redirect_uri")?,
        scopes: serde_json::from_str(&row.try_get::<String>("", "scopes")?)?,
        nonce: row.try_get("", "nonce")?,
        code_challenge: row.try_get("", "code_challenge")?,
        resource: row.try_get("", "resource")?,
        auth_time: row.try_get("", "auth_time")?,
        acr: row.try_get("", "acr")?,
        amr: serde_json::from_str(&row.try_get::<String>("", "amr")?)?,
        security_version: row.try_get::<i64>("", "security_version")?.max(0) as u64,
        expires_at: row.try_get("", "expires_at")?,
        used_at: row.try_get("", "used_at")?,
        created_at: row.try_get("", "created_at")?,
    })
}

pub(super) fn row_to_grant(row: QueryResult) -> anyhow::Result<GrantRecord> {
    Ok(GrantRecord {
        grant_id: row.try_get("", "grant_id")?,
        issuer: row.try_get("", "issuer")?,
        client_id: row.try_get("", "client_id")?,
        person_id: row.try_get("", "person_id")?,
        session_sid: row.try_get("", "session_sid")?,
        scopes: serde_json::from_str(&row.try_get::<String>("", "scopes")?)?,
        resource: row.try_get("", "resource")?,
        security_version: row.try_get::<i64>("", "security_version")?.max(0) as u64,
        source_code_hash: row.try_get("", "source_code_hash")?,
        auth_time: row.try_get("", "auth_time")?,
        acr: row.try_get("", "acr")?,
        amr: serde_json::from_str(&row.try_get::<String>("", "amr")?)?,
        nonce: row.try_get("", "nonce")?,
        created_at: row.try_get("", "created_at")?,
        revoked_at: row.try_get("", "revoked_at")?,
    })
}

pub(super) fn row_to_refresh(row: QueryResult) -> anyhow::Result<RefreshTokenRecord> {
    Ok(RefreshTokenRecord {
        token_hash: row.try_get("", "token_hash")?,
        grant_id: row.try_get("", "grant_id")?,
        issuer: row.try_get("", "issuer")?,
        client_id: row.try_get("", "client_id")?,
        state: row.try_get("", "state")?,
        issued_at: row.try_get("", "issued_at")?,
        idle_expires_at: row.try_get("", "idle_expires_at")?,
        absolute_expires_at: row.try_get("", "absolute_expires_at")?,
        used_at: row.try_get("", "used_at")?,
        replaced_by: row.try_get("", "replaced_by")?,
    })
}

pub(super) fn row_to_key(row: QueryResult) -> anyhow::Result<SigningKeyRecord> {
    Ok(SigningKeyRecord {
        issuer: row.try_get("", "issuer")?,
        kid: row.try_get("", "kid")?,
        state: row.try_get("", "state")?,
        public_jwk: row.try_get("", "public_jwk")?,
        private_key_ciphertext: row.try_get("", "private_key_ciphertext")?,
        root_key_id: row.try_get("", "root_key_id")?,
        created_at: row.try_get("", "created_at")?,
        activated_at: row.try_get("", "activated_at")?,
        retired_at: row.try_get("", "retired_at")?,
        revoked_at: row.try_get("", "revoked_at")?,
    })
}

pub(super) async fn insert_audit<C: ConnectionTrait>(
    connection: &C,
    now: i64,
    event: &AuditEventInput,
) -> anyhow::Result<()> {
    exec(
        connection,
        "INSERT INTO audit_events \
         (id, occurred_at, issuer, actor_person_id, actor_client_id, action, outcome, \
          reason_code, correlation_id, target, metadata) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            random_id().into(),
            now.into(),
            event.issuer.clone().into(),
            event.actor_person_id.clone().into(),
            event.actor_client_id.clone().into(),
            event.action.clone().into(),
            event.outcome.clone().into(),
            event.reason_code.clone().into(),
            event.correlation_id.clone().into(),
            event.target.clone().into(),
            event.metadata.clone().into(),
        ],
    )
    .await?;
    Ok(())
}

pub(super) async fn insert_audit_at(
    connection: &DatabaseConnection,
    now: i64,
    event: &AuditEventInput,
) -> anyhow::Result<()> {
    insert_audit(connection, now, event).await
}

pub(super) async fn insert_code_row<C: ConnectionTrait>(
    connection: &C,
    code: &AuthorizationCodeRecord,
) -> anyhow::Result<()> {
    exec(
        connection,
        "INSERT INTO authorization_codes \
         (code_hash, issuer, client_id, person_id, session_sid, redirect_uri, scopes, nonce, \
          code_challenge, resource, auth_time, acr, amr, security_version, expires_at, \
          used_at, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            code.code_hash.clone().into(),
            code.issuer.clone().into(),
            code.client_id.clone().into(),
            code.person_id.clone().into(),
            code.session_sid.clone().into(),
            code.redirect_uri.clone().into(),
            serde_json::to_string(&code.scopes)?.into(),
            code.nonce.clone().into(),
            code.code_challenge.clone().into(),
            code.resource.clone().into(),
            code.auth_time.into(),
            code.acr.clone().into(),
            serde_json::to_string(&code.amr)?.into(),
            (code.security_version as i64).into(),
            code.expires_at.into(),
            code.used_at.into(),
            code.created_at.into(),
        ],
    )
    .await?;
    Ok(())
}

pub(super) async fn insert_grant_row<C: ConnectionTrait>(
    connection: &C,
    grant: &GrantRecord,
) -> anyhow::Result<()> {
    exec(
        connection,
        "INSERT INTO grants \
         (grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
          security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, \
          revoked_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            grant.grant_id.clone().into(),
            grant.issuer.clone().into(),
            grant.client_id.clone().into(),
            grant.person_id.clone().into(),
            grant.session_sid.clone().into(),
            serde_json::to_string(&grant.scopes)?.into(),
            grant.resource.clone().into(),
            (grant.security_version as i64).into(),
            grant.source_code_hash.clone().into(),
            grant.auth_time.into(),
            grant.acr.clone().into(),
            serde_json::to_string(&grant.amr)?.into(),
            grant.nonce.clone().into(),
            grant.created_at.into(),
            grant.revoked_at.into(),
        ],
    )
    .await?;
    Ok(())
}

pub(super) async fn insert_access_row<C: ConnectionTrait>(
    connection: &C,
    token: &AccessTokenRecord,
) -> anyhow::Result<()> {
    exec(
        connection,
        "INSERT INTO access_tokens \
         (jti, grant_id, issuer, client_id, person_id, scope, audience, issued_at, \
          expires_at, revoked_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            token.jti.clone().into(),
            token.grant_id.clone().into(),
            token.issuer.clone().into(),
            token.client_id.clone().into(),
            token.person_id.clone().into(),
            token.scope.clone().into(),
            token.audience.clone().into(),
            token.issued_at.into(),
            token.expires_at.into(),
            token.revoked_at.into(),
        ],
    )
    .await?;
    Ok(())
}

pub(super) async fn insert_refresh_row<C: ConnectionTrait>(
    connection: &C,
    token: &RefreshTokenRecord,
) -> anyhow::Result<()> {
    exec(
        connection,
        "INSERT INTO refresh_tokens \
         (token_hash, grant_id, issuer, client_id, state, issued_at, idle_expires_at, \
          absolute_expires_at, used_at, replaced_by) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            token.token_hash.clone().into(),
            token.grant_id.clone().into(),
            token.issuer.clone().into(),
            token.client_id.clone().into(),
            token.state.clone().into(),
            token.issued_at.into(),
            token.idle_expires_at.into(),
            token.absolute_expires_at.into(),
            token.used_at.into(),
            token.replaced_by.clone().into(),
        ],
    )
    .await?;
    Ok(())
}
