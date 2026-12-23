use super::client_auth::parse_basic_auth;
use super::*;

#[test]
fn basic_auth_decodes_form_urlencoded_client_credentials() {
    let encoded = STANDARD.encode("client%2Da:secret%5Fvalue%2D1%3Aname");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        format!("Basic {encoded}").parse().unwrap(),
    );
    assert_eq!(
        parse_basic_auth(&headers).unwrap(),
        Some(("client-a".to_string(), "secret_value-1:name".to_string()))
    );
}

#[test]
fn basic_auth_rejects_invalid_percent_encoding_and_utf8() {
    for value in ["client%2:", "client%GG:secret", "%FF:secret"] {
        let encoded = STANDARD.encode(value);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Basic {encoded}").parse().unwrap(),
        );
        assert!(parse_basic_auth(&headers).is_err(), "{value}");
    }
}

#[test]
fn backchannel_retry_delay_grows_exponentially_and_caps_at_one_hour() {
    let delays = (0..=12)
        .map(super::backchannel::retry_delay_seconds)
        .collect::<Vec<_>>();
    assert_eq!(
        delays,
        vec![
            5, 10, 20, 40, 80, 160, 320, 640, 1280, 2560, 3600, 3600, 3600
        ]
    );
}
