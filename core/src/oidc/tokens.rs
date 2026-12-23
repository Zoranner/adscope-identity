use adscope_protocol::PersonSecuritySnapshot;
use adscope_store::oidc::OidcStore;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::CoreConfig;
use crate::oidc::{
    crypto::{random_id, random_urlsafe},
    keys::sign_jwt,
    store::{AccessTokenRecord, GrantRecord},
};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct IdTokenClaims {
    pub iss: String,
    pub sub: String,
    pub aud: String,
    pub exp: u64,
    pub iat: u64,
    pub auth_time: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    pub acr: String,
    pub amr: Vec<String>,
    pub sid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AccessTokenClaims {
    pub iss: String,
    pub sub: String,
    pub aud: String,
    pub exp: u64,
    pub iat: u64,
    pub client_id: String,
    pub scope: String,
    pub jti: String,
    pub sid: String,
    pub grant_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LogoutTokenClaims {
    pub iss: String,
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
    pub jti: String,
    pub events: serde_json::Value,
    pub sid: String,
    pub sub: String,
}

pub(crate) struct IdTokenInput<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub snapshot: &'a PersonSecuritySnapshot,
    pub scopes: &'a [String],
    pub allowed_groups: &'a [String],
    pub auth_time: u64,
    pub nonce: Option<&'a str>,
    pub acr: &'a str,
    pub amr: &'a [String],
    pub sid: &'a str,
    pub now: u64,
}

pub(crate) async fn issue_id_token(
    state: &AppState,
    input: IdTokenInput<'_>,
) -> anyhow::Result<String> {
    let IdTokenInput {
        issuer,
        client_id,
        snapshot,
        scopes,
        allowed_groups,
        auth_time,
        nonce,
        acr,
        amr,
        sid,
        now,
    } = input;
    let exp = now
        .checked_add(state.config.token_ttl_seconds)
        .ok_or_else(|| anyhow::anyhow!("ID token expiration overflow"))?;
    let profile = scopes.iter().any(|scope| scope == "profile");
    let email = scopes.iter().any(|scope| scope == "email");
    let groups = scopes.iter().any(|scope| scope == "groups") && !allowed_groups.is_empty();
    let claims = IdTokenClaims {
        iss: issuer.to_string(),
        sub: snapshot.person_id.clone(),
        aud: client_id.to_string(),
        exp,
        iat: now,
        auth_time,
        nonce: nonce.map(str::to_string),
        acr: acr.to_string(),
        amr: amr.to_vec(),
        sid: sid.to_string(),
        preferred_username: profile.then(|| snapshot.username.clone()).flatten(),
        name: profile.then(|| snapshot.display_name.clone()).flatten(),
        email: email.then(|| snapshot.email.clone()).flatten(),
        groups: groups.then(|| {
            snapshot
                .groups
                .iter()
                .filter(|group| allowed_groups.iter().any(|allowed| allowed == *group))
                .cloned()
                .collect()
        }),
    };
    sign_jwt(&state.oidc_store, &state.config, issuer, &claims).await
}

pub(crate) async fn issue_access_token(
    state: &AppState,
    grant: &GrantRecord,
    snapshot: &PersonSecuritySnapshot,
    now: u64,
) -> anyhow::Result<(String, AccessTokenRecord)> {
    let exp = now
        .checked_add(state.config.token_ttl_seconds)
        .ok_or_else(|| anyhow::anyhow!("access token expiration overflow"))?;
    let jti = random_id();
    let scope = grant.scopes.join(" ");
    let claims = AccessTokenClaims {
        iss: grant.issuer.clone(),
        sub: snapshot.person_id.clone(),
        aud: grant.resource.clone(),
        exp,
        iat: now,
        client_id: grant.client_id.clone(),
        scope: scope.clone(),
        jti: jti.clone(),
        sid: grant.session_sid.clone(),
        grant_id: grant.grant_id.clone(),
    };
    let token = sign_jwt(&state.oidc_store, &state.config, &grant.issuer, &claims).await?;
    let record = AccessTokenRecord {
        jti,
        grant_id: grant.grant_id.clone(),
        issuer: grant.issuer.clone(),
        client_id: grant.client_id.clone(),
        person_id: snapshot.person_id.clone(),
        scope,
        audience: grant.resource.clone(),
        issued_at: now as i64,
        expires_at: exp as i64,
        revoked_at: None,
    };
    Ok((token, record))
}

pub(crate) async fn issue_logout_token(
    state: &AppState,
    issuer: &str,
    client_id: &str,
    sid: &str,
    person_id: &str,
    now: u64,
) -> anyhow::Result<String> {
    issue_logout_token_parts(
        &state.oidc_store,
        &state.config,
        issuer,
        client_id,
        sid,
        person_id,
        now,
    )
    .await
}

pub(crate) async fn issue_logout_token_parts(
    store: &OidcStore,
    config: &CoreConfig,
    issuer: &str,
    client_id: &str,
    sid: &str,
    person_id: &str,
    now: u64,
) -> anyhow::Result<String> {
    let claims = LogoutTokenClaims {
        iss: issuer.to_string(),
        aud: client_id.to_string(),
        iat: now,
        exp: now
            .checked_add(config.token_ttl_seconds)
            .ok_or_else(|| anyhow::anyhow!("logout token expiration overflow"))?,
        jti: random_id(),
        events: json!({
            "http://schemas.openid.net/event/backchannel-logout": {}
        }),
        sid: sid.to_string(),
        sub: person_id.to_string(),
    };
    sign_jwt(store, config, issuer, &claims).await
}

pub(crate) fn new_refresh_token() -> anyhow::Result<(String, String)> {
    let token = random_urlsafe(32)?;
    Ok((crate::oidc::crypto::sha256_token(&token), token))
}
