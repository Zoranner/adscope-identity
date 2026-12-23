use axum::http::{Method, StatusCode};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ciborium::Value;
use p256::ecdsa::{SigningKey, signature::Signer};
use p256::elliptic_curve::rand_core::OsRng;
use serde_json::json;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

#[path = "support/api.rs"]
mod support;

use support::*;

fn cbor_map(entries: Vec<(Value, Value)>) -> Value {
    Value::Map(entries)
}

fn build_registration(
    challenge: &str,
    credential_id: &[u8],
    signing_key: &SigningKey,
) -> (String, String) {
    let client_data = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge,
        "origin": ISSUER_A,
    });
    let client_data_json = serde_json::to_vec(&client_data).unwrap();
    let verifying_key = signing_key.verifying_key();
    let point = verifying_key.to_encoded_point(false);
    let cose = cbor_map(vec![
        (Value::Integer(1.into()), Value::Integer(2.into())),
        (Value::Integer(3.into()), Value::Integer((-7).into())),
        (Value::Integer((-1).into()), Value::Integer(1.into())),
        (
            Value::Integer((-2).into()),
            Value::Bytes(point.x().unwrap().to_vec()),
        ),
        (
            Value::Integer((-3).into()),
            Value::Bytes(point.y().unwrap().to_vec()),
        ),
    ]);
    let mut cose_bytes = Vec::new();
    ciborium::ser::into_writer(&cose, &mut cose_bytes).unwrap();
    let mut auth_data = Vec::new();
    auth_data.extend_from_slice(&Sha256::digest(b"auth-a.example.com"));
    auth_data.push(0x01 | 0x04 | 0x40);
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
        URL_SAFE_NO_PAD.encode(client_data_json),
        URL_SAFE_NO_PAD.encode(attestation_bytes),
    )
}

fn build_assertion(
    challenge: &str,
    signing_key: &SigningKey,
    sign_count: u32,
) -> (String, String, String) {
    let client_data = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge,
        "origin": ISSUER_A,
    });
    let client_data_json = serde_json::to_vec(&client_data).unwrap();
    let mut authenticator_data = Vec::new();
    authenticator_data.extend_from_slice(&Sha256::digest(b"auth-a.example.com"));
    authenticator_data.push(0x01 | 0x04);
    authenticator_data.extend_from_slice(&sign_count.to_be_bytes());
    let mut signed = authenticator_data.clone();
    signed.extend_from_slice(&Sha256::digest(&client_data_json));
    let signature: p256::ecdsa::DerSignature = signing_key.sign(&signed);
    (
        URL_SAFE_NO_PAD.encode(client_data_json),
        URL_SAFE_NO_PAD.encode(authenticator_data),
        URL_SAFE_NO_PAD.encode(signature.as_bytes()),
    )
}

#[tokio::test]
async fn webauthn_registration_and_assertion_round_trip() {
    let env = test_env().await;
    let person_id = create_user(&env).await;
    env.validator.insert(
        "alice-token",
        session_context(&person_id, now_seconds(), "pwd", &["pwd"], 1, "alice-csrf"),
    );
    let options = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            "/api/me/webauthn/register/options",
            Some("alice-token"),
            Some("alice-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(options.status(), StatusCode::OK);
    let options = json_body(options).await;
    let challenge_id = options["challenge_id"].as_str().unwrap();
    let challenge = options["publicKey"]["challenge"].as_str().unwrap();
    let signing_key = SigningKey::random(&mut OsRng);
    let credential_id = b"credential-alice-1";
    let (client_data_json, attestation_object) =
        build_registration(challenge, credential_id, &signing_key);
    let complete = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::POST,
            "/api/me/webauthn/register/complete",
            Some("alice-token"),
            Some("alice-csrf"),
            Some(json!({
                "challenge_id": challenge_id,
                "credential_id": URL_SAFE_NO_PAD.encode(credential_id),
                "client_data_json": client_data_json,
                "attestation_object": attestation_object,
                "name": "测试密钥"
            })),
        ))
        .await
        .unwrap();
    assert_eq!(complete.status(), StatusCode::OK);
    let complete = json_body(complete).await;
    assert_eq!(complete["name"], "测试密钥");

    let identity = env.state.identity_api();
    let auth_options = identity
        .webauthn_options(&person_id, ISSUER_A)
        .await
        .unwrap()
        .unwrap();
    let auth_challenge_id = auth_options["challenge_id"].as_str().unwrap();
    let auth_challenge = auth_options["publicKey"]["challenge"].as_str().unwrap();
    let (client_data_json, authenticator_data, signature) =
        build_assertion(auth_challenge, &signing_key, 1);
    let wrong_issuer = identity
        .webauthn_complete(
            "https://auth-b.example.com",
            auth_challenge_id,
            &URL_SAFE_NO_PAD.encode(credential_id),
            &client_data_json,
            &authenticator_data,
            &signature,
        )
        .await
        .unwrap();
    assert!(wrong_issuer.is_none());
    let auth_complete = identity
        .webauthn_complete(
            ISSUER_A,
            auth_challenge_id,
            &URL_SAFE_NO_PAD.encode(credential_id),
            &client_data_json,
            &authenticator_data,
            &signature,
        )
        .await
        .unwrap();
    assert_eq!(auth_complete.unwrap().person_id, person_id);

    let credentials = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::GET,
            "/api/me/webauthn/credentials",
            Some("alice-token"),
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(
        json_body(credentials).await["credentials"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let removed = env
        .app
        .clone()
        .oneshot(portal_request(
            Method::DELETE,
            &format!(
                "/api/me/webauthn/credentials/{}",
                URL_SAFE_NO_PAD.encode(credential_id)
            ),
            Some("alice-token"),
            Some("alice-csrf"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        env.repository
            .get_security_version(&person_id)
            .await
            .unwrap(),
        2
    );
}
