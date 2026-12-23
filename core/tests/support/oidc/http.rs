use super::*;

pub(crate) async fn send_raw(
    state: &AppState,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Vec<u8>,
    content_type: Option<&str>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        builder = builder.header(*name, value);
    }
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let response = build_router(state.clone())
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

pub(crate) async fn send_json(
    state: &AppState,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let bytes = body
        .map(|value| value.to_string().into_bytes())
        .unwrap_or_default();
    let (status, headers, body) = send_raw(
        state,
        method,
        path,
        headers,
        bytes,
        Some("application/json"),
    )
    .await;
    let value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, headers, value)
}

pub(crate) async fn send_form(
    state: &AppState,
    path: &str,
    headers: &[(&str, String)],
    fields: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields.iter().copied())
        .finish()
        .into_bytes();
    send_raw(
        state,
        "POST",
        path,
        headers,
        body,
        Some("application/x-www-form-urlencoded"),
    )
    .await
}

pub(crate) fn portal_headers(key: &str) -> Vec<(&'static str, String)> {
    vec![("x-adscope-workload-key", key.to_string())]
}

pub(crate) fn session_headers(key: &str, session_token: &str) -> Vec<(&'static str, String)> {
    let mut headers = portal_headers(key);
    headers.push(("x-adscope-session-token", session_token.to_string()));
    headers
}

pub(crate) fn admin_headers() -> Vec<(&'static str, String)> {
    vec![
        ("x-adscope-workload-key", PORTAL_KEY_A.to_string()),
        ("x-adscope-session-token", ADMIN_TOKEN.to_string()),
        ("x-adscope-csrf-token", ADMIN_CSRF.to_string()),
    ]
}

pub(crate) fn basic_auth(client_id: &str, secret: &str) -> String {
    fn form_encode(value: &str) -> String {
        value
            .bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() {
                    (byte as char).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect()
    }
    format!(
        "Basic {}",
        STANDARD.encode(format!(
            "{}:{}",
            form_encode(client_id),
            form_encode(secret)
        ))
    )
}

pub(crate) fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub(crate) fn query_param(location: &str, name: &str) -> Option<String> {
    let url = Url::parse(location)
        .or_else(|_| Url::parse("https://placeholder.invalid").and_then(|base| base.join(location)))
        .ok()?;
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

pub(crate) fn authorize_path(
    client_id: &str,
    scope: &str,
    resource: Option<&str>,
    nonce: &str,
    challenge: &str,
) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    serializer
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", "https://rp.example/cb")
        .append_pair("scope", scope)
        .append_pair("state", "state-1")
        .append_pair("nonce", nonce)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256");
    if let Some(resource) = resource {
        serializer.append_pair("resource", resource);
    }
    format!("/oauth2/authorize?{}", serializer.finish())
}
