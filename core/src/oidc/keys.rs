use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, decode_header, encode,
};
use rsa::{
    RsaPrivateKey, RsaPublicKey,
    pkcs1::EncodeRsaPrivateKey,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding},
    traits::PublicKeyParts,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::config::CoreConfig;
use crate::oidc::{
    crypto::{decrypt_secret, encrypt_secret},
    store::{AuditEventInput, OidcStore, SigningKeyRecord},
};

const MAX_CLOCK_SKEW_SECONDS: u64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RsaJwk {
    pub kty: String,
    #[serde(rename = "use")]
    pub key_use: String,
    pub alg: String,
    pub kid: String,
    pub n: String,
    pub e: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct JwkSet {
    pub keys: Vec<RsaJwk>,
}

pub(crate) fn generate_key_record(
    issuer: &str,
    root_key: &[u8; 32],
    root_key_id: &str,
    state: &str,
    now: i64,
) -> anyhow::Result<SigningKeyRecord> {
    let private_key = RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 2048)?;
    let pem = private_key.to_pkcs8_pem(LineEnding::LF)?.to_string();
    key_record_from_pem(issuer, &pem, root_key, root_key_id, state, now)
}

pub(crate) fn key_record_from_pem(
    issuer: &str,
    pem: &str,
    root_key: &[u8; 32],
    root_key_id: &str,
    state: &str,
    now: i64,
) -> anyhow::Result<SigningKeyRecord> {
    let private_key = RsaPrivateKey::from_pkcs8_pem(pem)?;
    let public_key = RsaPublicKey::from(&private_key);
    anyhow::ensure!(
        public_key.n().bits() >= 2048,
        "RSA signing key must be at least 2048 bits"
    );
    let n = URL_SAFE_NO_PAD.encode(public_key.n().to_bytes_be());
    let e = URL_SAFE_NO_PAD.encode(public_key.e().to_bytes_be());
    let kid = hex::encode(Sha256::digest(format!("{n}.{e}").as_bytes()));
    let jwk = RsaJwk {
        kty: "RSA".to_string(),
        key_use: "sig".to_string(),
        alg: "RS256".to_string(),
        kid: kid.clone(),
        n,
        e,
    };
    let aad = format!("{issuer}|{kid}");
    let ciphertext = encrypt_secret(root_key, &aad, pem.as_bytes())?;
    Ok(SigningKeyRecord {
        issuer: issuer.to_string(),
        kid,
        state: state.to_string(),
        public_jwk: serde_json::to_string(&jwk)?,
        private_key_ciphertext: ciphertext,
        root_key_id: root_key_id.to_string(),
        created_at: now,
        activated_at: (state == "active").then_some(now),
        retired_at: None,
        revoked_at: None,
    })
}

pub(crate) fn decrypt_key_pem(
    config: &CoreConfig,
    key: &SigningKeyRecord,
) -> anyhow::Result<Vec<u8>> {
    let aad = format!("{}|{}", key.issuer, key.kid);
    if key.root_key_id == config.root_key_id {
        return decrypt_secret(&config.root_key, &aad, &key.private_key_ciphertext);
    }
    if let (Some(previous), Some(previous_id)) =
        (&config.previous_root_key, &config.previous_root_key_id)
        && key.root_key_id == *previous_id
    {
        return decrypt_secret(previous, &aad, &key.private_key_ciphertext);
    }
    if let Ok(pem) = decrypt_secret(&config.root_key, &aad, &key.private_key_ciphertext) {
        return Ok(pem);
    }
    if let Some(previous) = &config.previous_root_key {
        return decrypt_secret(previous, &aad, &key.private_key_ciphertext);
    }
    anyhow::bail!("signing key cannot be decrypted with the configured root keys")
}

pub(crate) async fn ensure_initial_keys(
    store: &OidcStore,
    config: &CoreConfig,
) -> anyhow::Result<()> {
    let now = crate::oidc::crypto::now_unix_seconds();
    for issuer in config.issuers.issuers() {
        if let Some(active) = store.get_active_signing_key(issuer.as_str()).await? {
            decrypt_key_pem(config, &active)?;
            continue;
        }
        let keys = store.list_signing_keys(issuer.as_str()).await?;
        if let Some(pending) = keys.iter().find(|key| key.state == "pending") {
            decrypt_key_pem(config, pending)?;
            if store
                .activate_pending_key(issuer.as_str(), &pending.kid, now, 0, None)
                .await?
            {
                continue;
            }
        }
        let mut key = generate_key_record(
            issuer.as_str(),
            &config.root_key,
            &config.root_key_id,
            "active",
            now,
        )?;
        let published_at = crate::oidc::crypto::now_unix_seconds();
        key.created_at = published_at;
        key.activated_at = Some(published_at);
        store.insert_signing_key(&key, None).await?;
    }
    Ok(())
}

pub(crate) async fn activate_signing_key(
    store: &OidcStore,
    issuer: &str,
    kid: &str,
    now: i64,
    min_pending_seconds: u64,
    audit: Option<&AuditEventInput>,
) -> anyhow::Result<bool> {
    store
        .activate_pending_key(issuer, kid, now, min_pending_seconds, audit)
        .await
}

pub(crate) async fn retire_signing_key(
    store: &OidcStore,
    issuer: &str,
    kid: &str,
    now: i64,
    min_retiring_seconds: u64,
    audit: Option<&AuditEventInput>,
) -> anyhow::Result<bool> {
    store
        .retire_signing_key(issuer, kid, now, min_retiring_seconds, audit)
        .await
}

pub(crate) async fn revoke_signing_key(
    store: &OidcStore,
    config: &CoreConfig,
    issuer: &str,
    kid: &str,
    now: i64,
    audit: Option<&AuditEventInput>,
) -> anyhow::Result<bool> {
    let Some(target) = store.get_signing_key(issuer, kid).await? else {
        return Ok(false);
    };
    let replacement = if target.state == "active" {
        let mut replacement =
            generate_key_record(issuer, &config.root_key, &config.root_key_id, "active", now)?;
        let published_at = crate::oidc::crypto::now_unix_seconds();
        replacement.created_at = published_at;
        replacement.activated_at = Some(published_at);
        Some(replacement)
    } else {
        None
    };
    store
        .revoke_signing_key(issuer, kid, replacement.as_ref(), now, audit)
        .await
}

pub(crate) async fn reencrypt_all_signing_keys(
    store: &OidcStore,
    config: &CoreConfig,
    now: i64,
    audit: Option<&AuditEventInput>,
) -> anyhow::Result<u64> {
    let mut updates = Vec::new();
    for issuer in config.issuers.issuers() {
        for key in store.list_signing_keys(issuer.as_str()).await? {
            let pem = decrypt_key_pem(config, &key)?;
            let aad = format!("{}|{}", key.issuer, key.kid);
            let ciphertext = encrypt_secret(&config.root_key, &aad, &pem)?;
            updates.push((
                key.issuer.clone(),
                key.kid.clone(),
                ciphertext,
                config.root_key_id.clone(),
            ));
        }
    }
    store.reencrypt_signing_keys(&updates, now, audit).await
}

pub(crate) async fn jwks_for_issuer(store: &OidcStore, issuer: &str) -> anyhow::Result<JwkSet> {
    let keys = store.list_jwks_signing_keys(issuer).await?;
    let keys = keys
        .into_iter()
        .map(|key| serde_json::from_str::<RsaJwk>(&key.public_jwk))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(JwkSet { keys })
}

pub(crate) async fn sign_jwt<T: Serialize>(
    store: &OidcStore,
    config: &CoreConfig,
    issuer: &str,
    claims: &T,
) -> anyhow::Result<String> {
    let key = store
        .get_active_signing_key(issuer)
        .await?
        .ok_or_else(|| anyhow::anyhow!("issuer has no active signing key"))?;
    let pem = decrypt_key_pem(config, &key)?;
    let private_key = RsaPrivateKey::from_pkcs8_pem(
        std::str::from_utf8(&pem).map_err(|_| anyhow::anyhow!("stored key is not UTF-8"))?,
    )?;
    let der = private_key.to_pkcs1_der()?;
    let encoding_key = EncodingKey::from_rsa_der(der.as_bytes());
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(key.kid);
    Ok(encode(&header, claims, &encoding_key)?)
}

pub(crate) async fn verify_jwt<T: DeserializeOwned>(
    store: &OidcStore,
    issuer: &str,
    token: &str,
    audience: Option<&str>,
    validate_exp: bool,
) -> anyhow::Result<T> {
    let header = decode_header(token)?;
    anyhow::ensure!(header.alg == Algorithm::RS256, "token must use RS256");
    let kid = header
        .kid
        .ok_or_else(|| anyhow::anyhow!("token kid is missing"))?;
    let key = store
        .get_signing_key(issuer, &kid)
        .await?
        .ok_or_else(|| anyhow::anyhow!("token kid is unknown"))?;
    anyhow::ensure!(
        matches!(key.state.as_str(), "pending" | "active" | "retiring"),
        "token kid is not usable"
    );
    let jwk: RsaJwk = serde_json::from_str(&key.public_jwk)?;
    let decoding_key = DecodingKey::from_rsa_components(&jwk.n, &jwk.e)?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.leeway = MAX_CLOCK_SKEW_SECONDS;
    validation.set_issuer(&[issuer]);
    validation.validate_exp = validate_exp;
    validation.validate_aud = audience.is_some();
    if let Some(audience) = audience {
        validation.set_audience(&[audience]);
    }
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    let claims = decode::<T>(token, &decoding_key, &validation)?.claims;
    Ok(claims)
}
