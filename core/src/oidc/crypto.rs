use std::time::{SystemTime, UNIX_EPOCH};

use adscope_issuer::constant_time_eq;
use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{TryRngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use url::{Host, Url};

pub(crate) fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn random_bytes(len: usize) -> anyhow::Result<Vec<u8>> {
    let mut bytes = vec![0_u8; len];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|error| anyhow::anyhow!("operating system random source unavailable: {error}"))?;
    Ok(bytes)
}

pub(crate) fn random_urlsafe(len: usize) -> anyhow::Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes(len)?))
}

pub(crate) fn random_id() -> String {
    let bytes = random_bytes(16).expect("operating system random source must be available");
    hex::encode(bytes)
}

pub(crate) fn sha256_hex(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub(crate) fn sha256_token(value: &str) -> String {
    format!("sha256:{}", sha256_hex(value))
}

pub(crate) fn pkce_s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub(crate) fn encrypt_secret(
    root_key: &[u8; 32],
    aad: &str,
    plaintext: &[u8],
) -> anyhow::Result<String> {
    let cipher = Aes256Gcm::new_from_slice(root_key)?;
    let nonce_bytes = random_bytes(12)?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let mut payload = Vec::with_capacity(aad.len() + 1 + plaintext.len());
    payload.extend_from_slice(aad.as_bytes());
    payload.push(0);
    payload.extend_from_slice(plaintext);
    let ciphertext = cipher
        .encrypt(nonce, payload.as_slice())
        .map_err(|_| anyhow::anyhow!("failed to encrypt secret"))?;
    Ok(format!(
        "v1:{}:{}",
        hex::encode(nonce_bytes),
        hex::encode(ciphertext)
    ))
}

pub(crate) fn decrypt_secret(
    root_key: &[u8; 32],
    aad: &str,
    ciphertext: &str,
) -> anyhow::Result<Vec<u8>> {
    let payload = ciphertext
        .strip_prefix("v1:")
        .ok_or_else(|| anyhow::anyhow!("unsupported key ciphertext"))?;
    let (nonce_hex, ciphertext_hex) = payload
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("invalid key ciphertext"))?;
    let nonce_bytes = hex::decode(nonce_hex)?;
    if nonce_bytes.len() != 12 {
        anyhow::bail!("invalid key nonce");
    }
    let ciphertext = hex::decode(ciphertext_hex)?;
    let cipher = Aes256Gcm::new_from_slice(root_key)?;
    let mut payload = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_slice())
        .map_err(|_| anyhow::anyhow!("failed to decrypt secret"))?;
    let prefix = format!("{aad}\0");
    if payload.len() < prefix.len()
        || !constant_time_eq(&payload[..prefix.len()], prefix.as_bytes())
    {
        anyhow::bail!("secret context does not match");
    }
    Ok(payload.split_off(prefix.len()))
}

pub(crate) fn validate_scopes(value: &str) -> anyhow::Result<Vec<String>> {
    let trimmed = value.trim();
    anyhow::ensure!(!trimmed.is_empty() && trimmed.len() <= 256, "invalid scope");
    let scopes = trimmed.split(' ').collect::<Vec<_>>();
    anyhow::ensure!(
        scopes.len() <= 5 && scopes.iter().all(|scope| !scope.is_empty()),
        "invalid scope list"
    );
    anyhow::ensure!(
        scopes.iter().all(|scope| matches!(
            *scope,
            "openid" | "profile" | "email" | "groups" | "offline_access"
        )),
        "unsupported scope"
    );
    anyhow::ensure!(scopes.contains(&"openid"), "openid scope is required");
    let mut unique = scopes.clone();
    unique.sort_unstable();
    unique.dedup();
    anyhow::ensure!(unique.len() == scopes.len(), "duplicate scope");
    Ok(scopes.into_iter().map(str::to_string).collect())
}

pub(crate) fn validate_client_id(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        (1..=128).contains(&value.chars().count())
            && value.bytes().all(|byte| byte.is_ascii_graphic()),
        "invalid client_id"
    );
    Ok(())
}

pub(crate) fn validate_client_name(value: &str) -> anyhow::Result<()> {
    let count = value.trim().chars().count();
    anyhow::ensure!((1..=100).contains(&count), "invalid client name");
    Ok(())
}

pub(crate) fn validate_state(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!((1..=512).contains(&value.chars().count()), "invalid state");
    Ok(())
}

pub(crate) fn validate_nonce(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!((1..=256).contains(&value.chars().count()), "invalid nonce");
    Ok(())
}

pub(crate) fn validate_code_challenge(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        value.len() == 43
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        "invalid code challenge"
    );
    Ok(())
}

pub(crate) fn validate_code_verifier(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        (43..=128).contains(&value.len())
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
            }),
        "invalid code verifier"
    );
    Ok(())
}

pub(crate) fn validate_redirect_uris(
    client_type: &str,
    redirect_uris: &[String],
) -> anyhow::Result<()> {
    anyhow::ensure!(
        (1..=10).contains(&redirect_uris.len()),
        "redirect URI count must be 1..=10"
    );
    for uri in redirect_uris {
        validate_redirect_uri_value(uri)?;
        let url = Url::parse(uri)?;
        if client_type == "public" && url.scheme() == "http" {
            anyhow::ensure!(is_loopback(&url), "public HTTP redirect must be loopback");
        } else {
            anyhow::ensure!(url.scheme() == "https", "redirect URI must use HTTPS");
        }
    }
    Ok(())
}

pub(crate) fn validate_redirect_match(
    registered: &[String],
    requested: &str,
) -> anyhow::Result<()> {
    validate_redirect_uri_value(requested)?;
    anyhow::ensure!(
        registered.iter().any(|uri| uri == requested),
        "redirect URI is not registered"
    );
    Ok(())
}

pub(crate) fn validate_post_logout_redirect_uris(uris: &[String]) -> anyhow::Result<()> {
    anyhow::ensure!(uris.len() <= 10, "too many post logout redirect URIs");
    for uri in uris {
        validate_redirect_uri_value(uri)?;
        let url = Url::parse(uri)?;
        anyhow::ensure!(
            url.scheme() == "https",
            "post logout redirect must use HTTPS"
        );
    }
    Ok(())
}

pub(crate) fn validate_backchannel_uri(uri: &str) -> anyhow::Result<()> {
    let url = Url::parse(uri)?;
    anyhow::ensure!(
        url.scheme() == "https"
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "back-channel logout URI must be an HTTPS URL without credentials or fragment"
    );
    Ok(())
}

pub(crate) fn userinfo_audience(issuer: &str) -> String {
    format!("{issuer}/oauth2/userinfo")
}

fn validate_redirect_uri_value(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(value.len() <= 2048, "redirect URI is too long");
    let url = Url::parse(value)?;
    anyhow::ensure!(
        !url.cannot_be_a_base()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "invalid redirect URI"
    );
    Ok(())
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_matches_rfc7636_vector() {
        assert_eq!(
            pkce_s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn encrypted_secret_binds_context() {
        let key = [7_u8; 32];
        let encrypted = encrypt_secret(&key, "issuer|kid", b"private-key").unwrap();
        assert_eq!(
            decrypt_secret(&key, "issuer|kid", &encrypted).unwrap(),
            b"private-key"
        );
        assert!(decrypt_secret(&key, "other|kid", &encrypted).is_err());
        assert!(decrypt_secret(&[8_u8; 32], "issuer|kid", &encrypted).is_err());
    }

    #[test]
    fn redirect_exact_match_and_loopback_rules_hold() {
        validate_redirect_uris("public", &["http://127.0.0.1:41000/callback".to_string()]).unwrap();
        assert!(
            validate_redirect_uris(
                "confidential",
                &["http://127.0.0.1:41000/callback".to_string()],
            )
            .is_err()
        );
        validate_redirect_match(
            &["https://client.example.com/cb?x=1".to_string()],
            "https://client.example.com/cb?x=1",
        )
        .unwrap();
        assert!(
            validate_redirect_match(
                &["https://client.example.com/cb?x=1".to_string()],
                "https://client.example.com/cb?x=2",
            )
            .is_err()
        );
    }
}
