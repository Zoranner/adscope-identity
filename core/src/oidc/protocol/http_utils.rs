use super::*;

pub(super) fn request_issuer(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<String, OidcApiError> {
    state
        .config
        .issuers
        .request_issuer(headers)
        .map(str::to_string)
        .ok_or(OidcApiError::NotFound)
}

pub(super) fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

pub(super) fn parse_query(query: Option<&str>) -> Result<HashMap<String, String>, OidcApiError> {
    let Some(query) = query else {
        return Ok(HashMap::new());
    };
    if query.len() > OIDC_BODY_LIMIT_BYTES || !has_valid_form_encoding(query.as_bytes()) {
        return Err(OidcApiError::InvalidRequest);
    }
    parse_form(query.as_bytes())
}

pub(super) fn parse_form(bytes: &[u8]) -> Result<HashMap<String, String>, OidcApiError> {
    if bytes.len() > OIDC_BODY_LIMIT_BYTES || !has_valid_form_encoding(bytes) {
        return Err(OidcApiError::InvalidRequest);
    }
    let mut fields = HashMap::new();
    for (key, value) in url::form_urlencoded::parse(bytes) {
        if fields
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return Err(OidcApiError::InvalidRequest);
        }
    }
    Ok(fields)
}

pub(super) fn form_into<T: serde::de::DeserializeOwned>(
    fields: HashMap<String, String>,
) -> Result<T, OidcApiError> {
    let value = serde_json::Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key, serde_json::Value::String(value)))
            .collect(),
    );
    serde_json::from_value(value).map_err(|_| OidcApiError::InvalidRequest)
}

pub(super) fn has_valid_form_encoding(value: &[u8]) -> bool {
    value.split(|byte| *byte == b'&').all(|pair| {
        let (name, value) = match pair.iter().position(|byte| *byte == b'=') {
            Some(separator) => (&pair[..separator], &pair[separator + 1..]),
            None => (pair, &[][..]),
        };
        [name, value].into_iter().all(valid_form_component)
    })
}

pub(super) fn valid_form_component(value: &[u8]) -> bool {
    let mut decoded = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        match value[index] {
            b'%' => {
                if index + 2 >= value.len()
                    || !value[index + 1].is_ascii_hexdigit()
                    || !value[index + 2].is_ascii_hexdigit()
                {
                    return false;
                }
                let high = hex_value(value[index + 1]);
                let low = hex_value(value[index + 2]);
                decoded.push((high << 4) | low);
                index += 3;
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    std::str::from_utf8(&decoded).is_ok()
}

pub(super) fn hex_value(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        b'A'..=b'F' => value - b'A' + 10,
        _ => unreachable!("hex value is validated before conversion"),
    }
}

pub(super) fn has_form_content_type(headers: &HeaderMap) -> bool {
    let mut values = headers.get_all(header::CONTENT_TYPE).iter();
    let Some(value) = values.next() else {
        return false;
    };
    if values.next().is_some() {
        return false;
    }
    value
        .to_str()
        .ok()
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| {
            value
                .trim()
                .eq_ignore_ascii_case("application/x-www-form-urlencoded")
        })
}

pub(super) fn redirect(location: &str) -> Response {
    let mut response = Redirect::to(location).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) fn redirect_to_login(continue_path: &str, reauth: bool, acr: Option<&str>) -> Response {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    serializer.append_pair("continue", continue_path);
    if reauth {
        serializer.append_pair("reauth", "1");
    }
    if let Some(acr) = acr {
        serializer.append_pair("acr", acr);
    }
    redirect(&format!("/login?{}", serializer.finish()))
}

pub(super) fn redirect_code(redirect_uri: &str, code: &str, state: &str) -> Response {
    let Ok(mut url) = Url::parse(redirect_uri) else {
        return OidcApiError::ServerError.into_response();
    };
    url.query_pairs_mut()
        .append_pair("code", code)
        .append_pair("state", state);
    redirect(url.as_str())
}

pub(super) fn redirect_error(redirect_uri: &str, state: Option<&str>, error: &str) -> Response {
    let Ok(mut url) = Url::parse(redirect_uri) else {
        return OidcApiError::ServerError.into_response();
    };
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("error", error);
        if let Some(state) = state {
            query.append_pair("state", state);
        }
    }
    redirect(url.as_str())
}

pub(super) fn url_encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

pub(super) fn token_json(value: serde_json::Value) -> Response {
    let mut response = Json(value).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

pub(super) fn no_store() -> [(header::HeaderName, &'static str); 1] {
    [(header::CACHE_CONTROL, "no-store")]
}

pub(super) struct ProtocolAudit<'a> {
    pub(super) issuer: &'a str,
    pub(super) actor_person_id: Option<&'a str>,
    pub(super) actor_client_id: Option<&'a str>,
    pub(super) action: &'a str,
    pub(super) outcome: &'a str,
    pub(super) reason_code: Option<&'a str>,
    pub(super) target: Option<&'a str>,
}

pub(super) async fn audit(state: &AppState, entry: ProtocolAudit<'_>) {
    let ProtocolAudit {
        issuer,
        actor_person_id,
        actor_client_id,
        action,
        outcome,
        reason_code,
        target,
    } = entry;
    let _ = state
        .oidc_store
        .append_audit(
            crate::oidc::crypto::now_unix_seconds(),
            &crate::oidc::store::AuditEventInput {
                issuer: Some(issuer.to_string()),
                actor_person_id: actor_person_id.map(str::to_string),
                actor_client_id: actor_client_id.map(str::to_string),
                action: action.to_string(),
                outcome: outcome.to_string(),
                reason_code: reason_code.map(str::to_string),
                correlation_id: None,
                target: target.map(str::to_string),
                metadata: None,
            },
        )
        .await;
}
