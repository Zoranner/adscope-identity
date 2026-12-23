use base64::{
    Engine as _, engine::general_purpose::URL_SAFE, engine::general_purpose::URL_SAFE_NO_PAD,
};
use ciborium::Value;
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::auth::constant_time_eq;

use adscope_store::WebAuthnCredentialRecord;

pub(crate) const CHALLENGE_TTL_SECONDS: u64 = 300;
pub(crate) const RP_NAME: &str = "Adscope";
const FLAG_USER_PRESENT: u8 = 0x01;
const FLAG_USER_VERIFIED: u8 = 0x04;
const FLAG_ATTESTED_CREDENTIAL_DATA: u8 = 0x40;

pub(crate) fn random_challenge() -> anyhow::Result<String> {
    let mut bytes = [0_u8; 32];
    rand::fill(&mut bytes);
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(crate) fn rp_id(issuer: &str) -> anyhow::Result<String> {
    let url = Url::parse(issuer)?;
    url.host_str()
        .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
        .filter(|host| !host.is_empty())
        .ok_or_else(|| anyhow::anyhow!("issuer has no host"))
}

pub(crate) fn encode_base64url(value: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(value)
}

pub(crate) fn decode_base64url(value: &str) -> anyhow::Result<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(value)
        .or_else(|_| URL_SAFE.decode(value))
        .map_err(|_| anyhow::anyhow!("invalid base64url value"))
}

pub(crate) struct VerifiedRegistration {
    pub credential_id: String,
    pub public_key: String,
    pub sign_count: u64,
}

pub(crate) struct VerifiedAssertion {
    pub sign_count: u64,
}

#[derive(Debug, Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
    #[serde(default, rename = "crossOrigin")]
    cross_origin: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredPublicKey {
    x: String,
    y: String,
}

pub(crate) fn verify_registration(
    expected_challenge: &str,
    issuer: &str,
    expected_credential_id: &str,
    client_data_json_base64: &str,
    attestation_object_base64: &str,
) -> anyhow::Result<VerifiedRegistration> {
    let client_data_json = decode_base64url(client_data_json_base64)?;
    verify_client_data(
        &client_data_json,
        "webauthn.create",
        expected_challenge,
        issuer,
    )?;
    let attestation_object = decode_base64url(attestation_object_base64)?;
    let attestation: Value = ciborium::de::from_reader(&mut &attestation_object[..])
        .map_err(|_| anyhow::anyhow!("invalid attestation object"))?;
    let Value::Map(map) = attestation else {
        anyhow::bail!("attestation object must be a CBOR map");
    };
    let fmt = cbor_text(map_get_text(&map, "fmt"))
        .ok_or_else(|| anyhow::anyhow!("attestation format is missing"))?;
    anyhow::ensure!(fmt == "none", "only none attestation is supported");
    let auth_data = match map_get_text(&map, "authData") {
        Some(Value::Bytes(bytes)) => bytes.as_slice(),
        _ => anyhow::bail!("attestation authData is missing"),
    };
    anyhow::ensure!(
        auth_data.len() >= 55,
        "registration authenticator data is too short"
    );
    let rp_id_hash = &auth_data[..32];
    let expected_rp_id = rp_id(issuer)?;
    anyhow::ensure!(
        constant_time_eq(rp_id_hash, &Sha256::digest(expected_rp_id.as_bytes())),
        "rpIdHash does not match issuer host"
    );
    let flags = auth_data[32];
    anyhow::ensure!(flags & FLAG_USER_PRESENT != 0, "user presence is required");
    anyhow::ensure!(
        flags & FLAG_USER_VERIFIED != 0,
        "user verification is required"
    );
    anyhow::ensure!(
        flags & FLAG_ATTESTED_CREDENTIAL_DATA != 0,
        "attested credential data is required"
    );
    let sign_count =
        u32::from_be_bytes([auth_data[33], auth_data[34], auth_data[35], auth_data[36]]);
    let mut offset = 37 + 16;
    anyhow::ensure!(
        offset + 2 <= auth_data.len(),
        "credential id length is missing"
    );
    let credential_id_len = u16::from_be_bytes([auth_data[offset], auth_data[offset + 1]]) as usize;
    offset += 2;
    anyhow::ensure!(
        offset + credential_id_len <= auth_data.len(),
        "credential id is truncated"
    );
    let credential_id = &auth_data[offset..offset + credential_id_len];
    offset += credential_id_len;
    let expected_credential_id = decode_base64url(expected_credential_id)?;
    anyhow::ensure!(
        constant_time_eq(credential_id, &expected_credential_id),
        "credential id does not match"
    );
    let cose_key: Value = ciborium::de::from_reader(&mut &auth_data[offset..])
        .map_err(|_| anyhow::anyhow!("invalid credential public key"))?;
    let public_key = parse_cose_public_key(&cose_key)?;

    Ok(VerifiedRegistration {
        credential_id: encode_base64url(credential_id),
        public_key: serde_json::to_string(&public_key)?,
        sign_count: u64::from(sign_count),
    })
}

pub(crate) fn verify_assertion(
    record: &WebAuthnCredentialRecord,
    expected_challenge: &str,
    issuer: &str,
    client_data_json_base64: &str,
    authenticator_data_base64: &str,
    signature_base64: &str,
) -> anyhow::Result<VerifiedAssertion> {
    let client_data_json = decode_base64url(client_data_json_base64)?;
    verify_client_data(
        &client_data_json,
        "webauthn.get",
        expected_challenge,
        issuer,
    )?;
    let authenticator_data = decode_base64url(authenticator_data_base64)?;
    anyhow::ensure!(
        authenticator_data.len() >= 37,
        "assertion authenticator data is too short"
    );
    let rp_id_hash = &authenticator_data[..32];
    let expected_rp_id = rp_id(issuer)?;
    anyhow::ensure!(
        constant_time_eq(rp_id_hash, &Sha256::digest(expected_rp_id.as_bytes())),
        "rpIdHash does not match issuer host"
    );
    let flags = authenticator_data[32];
    anyhow::ensure!(flags & FLAG_USER_PRESENT != 0, "user presence is required");
    anyhow::ensure!(
        flags & FLAG_USER_VERIFIED != 0,
        "user verification is required"
    );
    let sign_count = u32::from_be_bytes([
        authenticator_data[33],
        authenticator_data[34],
        authenticator_data[35],
        authenticator_data[36],
    ]);
    let sign_count = u64::from(sign_count);
    if record.sign_count != 0 || sign_count != 0 {
        anyhow::ensure!(
            sign_count > record.sign_count,
            "authenticator sign counter did not increase"
        );
    }

    let signature = Signature::from_der(&decode_base64url(signature_base64)?)
        .map_err(|_| anyhow::anyhow!("invalid assertion signature"))?;
    let stored: StoredPublicKey = serde_json::from_str(&record.public_key)?;
    let x = decode_base64url(&stored.x)?;
    let y = decode_base64url(&stored.y)?;
    anyhow::ensure!(x.len() == 32 && y.len() == 32, "invalid P-256 point");
    let mut sec1 = Vec::with_capacity(65);
    sec1.push(0x04);
    sec1.extend_from_slice(&x);
    sec1.extend_from_slice(&y);
    let verifying_key = VerifyingKey::from_sec1_bytes(&sec1)
        .map_err(|_| anyhow::anyhow!("invalid P-256 public key"))?;
    let mut signed = Vec::with_capacity(authenticator_data.len() + 32);
    signed.extend_from_slice(&authenticator_data);
    signed.extend_from_slice(&Sha256::digest(&client_data_json));
    verifying_key
        .verify(&signed, &signature)
        .map_err(|_| anyhow::anyhow!("assertion signature is invalid"))?;

    Ok(VerifiedAssertion { sign_count })
}

fn verify_client_data(
    client_data_json: &[u8],
    expected_type: &str,
    expected_challenge: &str,
    expected_origin: &str,
) -> anyhow::Result<()> {
    let client_data: ClientData = serde_json::from_slice(client_data_json)
        .map_err(|_| anyhow::anyhow!("invalid clientDataJSON"))?;
    anyhow::ensure!(
        client_data.kind == expected_type,
        "clientDataJSON type does not match"
    );
    anyhow::ensure!(
        constant_time_eq(
            client_data.challenge.as_bytes(),
            expected_challenge.as_bytes()
        ),
        "clientDataJSON challenge does not match"
    );
    anyhow::ensure!(
        client_data.cross_origin != Some(true),
        "cross-origin WebAuthn is not allowed"
    );
    let expected_origin = Url::parse(expected_origin)?.origin().ascii_serialization();
    let provided_origin = Url::parse(&client_data.origin)?
        .origin()
        .ascii_serialization();
    anyhow::ensure!(
        provided_origin == expected_origin,
        "clientDataJSON origin does not match issuer"
    );
    Ok(())
}

fn parse_cose_public_key(value: &Value) -> anyhow::Result<StoredPublicKey> {
    let Value::Map(map) = value else {
        anyhow::bail!("credential public key must be a CBOR map");
    };
    let kty =
        cbor_i64(map_get_int(map, 1)).ok_or_else(|| anyhow::anyhow!("COSE kty is missing"))?;
    let alg =
        cbor_i64(map_get_int(map, 3)).ok_or_else(|| anyhow::anyhow!("COSE alg is missing"))?;
    let crv =
        cbor_i64(map_get_int(map, -1)).ok_or_else(|| anyhow::anyhow!("COSE crv is missing"))?;
    anyhow::ensure!(kty == 2, "only EC2 WebAuthn credentials are supported");
    anyhow::ensure!(alg == -7, "only ES256 WebAuthn credentials are supported");
    anyhow::ensure!(crv == 1, "only P-256 WebAuthn credentials are supported");
    let x = match map_get_int(map, -2) {
        Some(Value::Bytes(bytes)) => bytes.clone(),
        _ => anyhow::bail!("COSE x coordinate is missing"),
    };
    let y = match map_get_int(map, -3) {
        Some(Value::Bytes(bytes)) => bytes.clone(),
        _ => anyhow::bail!("COSE y coordinate is missing"),
    };
    anyhow::ensure!(x.len() == 32 && y.len() == 32, "invalid P-256 point");
    Ok(StoredPublicKey {
        x: encode_base64url(&x),
        y: encode_base64url(&y),
    })
}

fn map_get_int(map: &[(Value, Value)], key: i64) -> Option<&Value> {
    map.iter()
        .find(|(candidate, _)| cbor_i64(Some(candidate)) == Some(key))
        .map(|(_, value)| value)
}

fn map_get_text<'a>(map: &'a [(Value, Value)], key: &str) -> Option<&'a Value> {
    map.iter()
        .find(|(candidate, _)| matches!(candidate, Value::Text(text) if text == key))
        .map(|(_, value)| value)
}

fn cbor_text(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::Text(text)) => Some(text.as_str()),
        _ => None,
    }
}

fn cbor_i64(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Integer(integer)) => i64::try_from(*integer).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::SigningKey;
    use p256::elliptic_curve::rand_core::OsRng;

    const ISSUER: &str = "https://auth-a.example.com";

    fn cbor_map(entries: Vec<(Value, Value)>) -> Value {
        Value::Map(entries)
    }

    fn make_registration(
        challenge: &str,
        credential_id: &[u8],
        signing_key: &SigningKey,
    ) -> (String, String) {
        let client_data = serde_json::json!({
            "type": "webauthn.create",
            "challenge": challenge,
            "origin": ISSUER,
        });
        let client_data_json = serde_json::to_vec(&client_data).unwrap();
        let verifying_key = signing_key.verifying_key();
        let point = verifying_key.to_encoded_point(false);
        let x = point.x().unwrap().to_vec();
        let y = point.y().unwrap().to_vec();
        let cose = cbor_map(vec![
            (Value::Integer(1.into()), Value::Integer(2.into())),
            (Value::Integer(3.into()), Value::Integer((-7).into())),
            (Value::Integer((-1).into()), Value::Integer(1.into())),
            (Value::Integer((-2).into()), Value::Bytes(x)),
            (Value::Integer((-3).into()), Value::Bytes(y)),
        ]);
        let mut cose_bytes = Vec::new();
        ciborium::ser::into_writer(&cose, &mut cose_bytes).unwrap();
        let mut auth_data = Vec::new();
        auth_data.extend_from_slice(&Sha256::digest(rp_id(ISSUER).unwrap().as_bytes()));
        auth_data.push(FLAG_USER_PRESENT | FLAG_USER_VERIFIED | FLAG_ATTESTED_CREDENTIAL_DATA);
        auth_data.extend_from_slice(&0_u32.to_be_bytes());
        auth_data.extend_from_slice(&[0_u8; 16]);
        auth_data.extend_from_slice(&(credential_id.len() as u16).to_be_bytes());
        auth_data.extend_from_slice(credential_id);
        auth_data.extend_from_slice(&cose_bytes);
        let attestation = cbor_map(vec![
            (
                Value::Text("fmt".to_string()),
                Value::Text("none".to_string()),
            ),
            (Value::Text("attStmt".to_string()), Value::Map(Vec::new())),
            (Value::Text("authData".to_string()), Value::Bytes(auth_data)),
        ]);
        let mut attestation_bytes = Vec::new();
        ciborium::ser::into_writer(&attestation, &mut attestation_bytes).unwrap();
        (
            encode_base64url(&client_data_json),
            encode_base64url(&attestation_bytes),
        )
    }

    #[test]
    fn registration_and_assertion_verify_real_es256_signatures() {
        let signing_key = SigningKey::random(&mut OsRng);
        let credential_id = b"credential-1234567890";
        let challenge = "challenge-registration";
        let (client_data, attestation) = make_registration(challenge, credential_id, &signing_key);

        let verified = verify_registration(
            challenge,
            ISSUER,
            &encode_base64url(credential_id),
            &client_data,
            &attestation,
        )
        .unwrap();
        assert_eq!(verified.credential_id, encode_base64url(credential_id));
        assert_eq!(verified.sign_count, 0);

        let record = WebAuthnCredentialRecord {
            credential_id: verified.credential_id,
            person_id: "person-1".to_string(),
            name: "key".to_string(),
            public_key: verified.public_key,
            sign_count: 0,
            created_at: 0,
            last_used_at: None,
        };

        let assertion_challenge = "challenge-assertion";
        let client_data = serde_json::json!({
            "type": "webauthn.get",
            "challenge": assertion_challenge,
            "origin": ISSUER,
        });
        let client_data_json = serde_json::to_vec(&client_data).unwrap();
        let mut authenticator_data = Vec::new();
        authenticator_data.extend_from_slice(&Sha256::digest(rp_id(ISSUER).unwrap().as_bytes()));
        authenticator_data.push(FLAG_USER_PRESENT | FLAG_USER_VERIFIED);
        authenticator_data.extend_from_slice(&1_u32.to_be_bytes());
        let mut signed = authenticator_data.clone();
        signed.extend_from_slice(&Sha256::digest(&client_data_json));
        let signature: p256::ecdsa::DerSignature =
            p256::ecdsa::signature::Signer::sign(&signing_key, &signed);
        let verified_assertion = verify_assertion(
            &record,
            assertion_challenge,
            ISSUER,
            &encode_base64url(&client_data_json),
            &encode_base64url(&authenticator_data),
            &encode_base64url(signature.as_bytes()),
        )
        .unwrap();
        assert_eq!(verified_assertion.sign_count, 1);
    }

    #[test]
    fn verification_rejects_wrong_origin_and_wrong_credential_id() {
        let signing_key = SigningKey::random(&mut OsRng);
        let credential_id = b"credential-1234567890";
        let (client_data, attestation) =
            make_registration("challenge", credential_id, &signing_key);
        assert!(
            verify_registration(
                "challenge",
                ISSUER,
                &encode_base64url(b"another-credential"),
                &client_data,
                &attestation,
            )
            .is_err()
        );
        assert!(
            verify_registration(
                "challenge",
                "https://auth-b.example.com",
                &encode_base64url(credential_id),
                &client_data,
                &attestation,
            )
            .is_err()
        );
    }
}
