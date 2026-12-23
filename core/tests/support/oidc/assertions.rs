use super::*;

pub(crate) fn verify_jwt(token: &str, jwks: &Value, issuer: &str, audience: &str) -> Value {
    let header = decode_header(token).unwrap();
    let kid = header.kid.unwrap();
    let jwk = jwks["keys"]
        .as_array()
        .unwrap()
        .iter()
        .find(|key| key["kid"] == kid)
        .unwrap();
    let decoding_key =
        DecodingKey::from_rsa_components(jwk["n"].as_str().unwrap(), jwk["e"].as_str().unwrap())
            .unwrap();
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[audience]);
    let data = decode::<Value>(token, &decoding_key, &validation).unwrap();
    data.claims
}

pub(crate) fn session_context(
    issuer: &str,
    sid: &str,
    token: &str,
    person_id: &str,
    security_version: u64,
    acr: &str,
) -> SessionContext {
    let _ = token;
    SessionContext {
        sid: sid.to_string(),
        issuer: issuer.to_string(),
        person_id: person_id.to_string(),
        auth_time: now_seconds().max(0) as u64,
        acr: acr.to_string(),
        amr: vec![acr.to_string()],
        security_version,
        csrf_token: format!("csrf-{sid}"),
    }
}

pub(crate) struct SeedGrant<'a> {
    pub(crate) grant_id: &'a str,
    pub(crate) person_id: &'a str,
    pub(crate) sid: &'a str,
    pub(crate) client_id: &'a str,
    pub(crate) resource: &'a str,
    pub(crate) refresh_hash: &'a str,
    pub(crate) now: i64,
}

pub(crate) async fn seed_grant_refresh(
    database: &sea_orm::DatabaseConnection,
    grant: SeedGrant<'_>,
) {
    let SeedGrant {
        grant_id,
        person_id,
        sid,
        client_id,
        resource,
        refresh_hash,
        now,
    } = grant;
    database
        .execute_unprepared(&format!(
            "INSERT INTO grants \
             (grant_id, issuer, client_id, person_id, session_sid, scopes, resource, \
              security_version, source_code_hash, auth_time, acr, amr, nonce, created_at, revoked_at) \
             VALUES ('{grant_id}', '{ISSUER_A}', '{client_id}', '{person_id}', '{sid}', \
                     '[\"openid\",\"offline_access\"]', '{resource}', 2, NULL, {now}, \
                     'pwd', '[\"pwd\"]', NULL, {now}, NULL)"
        ))
        .await
        .unwrap();
    database
        .execute_unprepared(&format!(
            "INSERT INTO refresh_tokens \
             (token_hash, grant_id, issuer, client_id, state, issued_at, idle_expires_at, \
              absolute_expires_at, used_at, replaced_by) \
             VALUES ('{refresh_hash}', '{grant_id}', '{ISSUER_A}', '{client_id}', 'current', \
                     {now}, {}, {}, NULL, NULL)",
            now + 3_600,
            now + 86_400
        ))
        .await
        .unwrap();
}

pub(crate) async fn invalid_code_exchange_status(
    state: &AppState,
    client_id: &str,
    secret: &str,
    code_verifier: &str,
) -> StatusCode {
    send_form(
        state,
        "/oauth2/token",
        &[
            ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
            ("authorization", basic_auth(client_id, secret)),
        ],
        &[
            ("grant_type", "authorization_code"),
            ("code", "not-a-code"),
            ("redirect_uri", "https://rp.example/cb"),
            ("code_verifier", code_verifier),
        ],
    )
    .await
    .0
}
