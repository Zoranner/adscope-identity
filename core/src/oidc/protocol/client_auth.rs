use super::http_utils::single_header;
use super::*;

pub(super) async fn authenticate_client(
    state: &AppState,
    issuer: &str,
    headers: &HeaderMap,
    fields: &HashMap<String, String>,
) -> Result<ClientRecord, OidcApiError> {
    let basic = parse_basic_auth(headers)?;
    let body_id = fields.get("client_id").cloned();
    let body_secret = fields.get("client_secret").cloned();
    if basic.is_some() && body_secret.is_some() {
        return Err(OidcApiError::InvalidClient);
    }
    let (client_id, secret) = match (basic, body_secret) {
        (Some((id, secret)), None) => {
            if body_id.as_deref().is_some_and(|body_id| body_id != id) {
                return Err(OidcApiError::InvalidClient);
            }
            (id, Some(secret))
        }
        (None, Some(secret)) => {
            let id = body_id.ok_or(OidcApiError::InvalidClient)?;
            (id, Some(secret))
        }
        (None, None) => (body_id.ok_or(OidcApiError::InvalidClient)?, None),
        (Some(_), Some(_)) => return Err(OidcApiError::InvalidClient),
    };
    validate_client_id(&client_id).map_err(|_| OidcApiError::InvalidClient)?;
    let client = state
        .oidc_store
        .get_client_by_issuer_id(issuer, &client_id)
        .await
        .map_err(|_| OidcApiError::ServerError)?
        .filter(|client| client.enabled)
        .ok_or(OidcApiError::InvalidClient)?;
    if client.is_confidential() {
        let secret = secret.ok_or(OidcApiError::InvalidClient)?;
        if !state
            .oidc_store
            .client_has_valid_secret(issuer, &client.client_id, &secret)
            .await
            .map_err(|_| OidcApiError::ServerError)?
        {
            return Err(OidcApiError::InvalidClient);
        }
    } else if secret.is_some() {
        return Err(OidcApiError::InvalidClient);
    }
    Ok(client)
}

pub(super) fn parse_basic_auth(
    headers: &HeaderMap,
) -> Result<Option<(String, String)>, OidcApiError> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(OidcApiError::InvalidClient);
    }
    let value = value.to_str().map_err(|_| OidcApiError::InvalidClient)?;
    let (scheme, encoded) = value.split_once(' ').ok_or(OidcApiError::InvalidClient)?;
    if !scheme.eq_ignore_ascii_case("Basic")
        || encoded.is_empty()
        || encoded.chars().any(char::is_whitespace)
    {
        return Err(OidcApiError::InvalidClient);
    }
    let decoded = STANDARD
        .decode(encoded)
        .map_err(|_| OidcApiError::InvalidClient)?;
    let decoded = String::from_utf8(decoded).map_err(|_| OidcApiError::InvalidClient)?;
    let (client_id, secret) = decoded.split_once(':').ok_or(OidcApiError::InvalidClient)?;
    let client_id = decode_basic_auth_component(client_id)?;
    let secret = decode_basic_auth_component(secret)?;
    if client_id.is_empty() || secret.is_empty() {
        return Err(OidcApiError::InvalidClient);
    }
    Ok(Some((client_id.to_string(), secret.to_string())))
}

fn decode_basic_auth_component(value: &str) -> Result<String, OidcApiError> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(OidcApiError::InvalidClient);
                }
                let high = decode_hex_digit(bytes[index + 1]).ok_or(OidcApiError::InvalidClient)?;
                let low = decode_hex_digit(bytes[index + 2]).ok_or(OidcApiError::InvalidClient)?;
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
    String::from_utf8(decoded).map_err(|_| OidcApiError::InvalidClient)
}

fn decode_hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

pub(super) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = single_header(headers, header::AUTHORIZATION.as_str())?;
    let (scheme, token) = value.split_once(' ')?;
    (scheme.eq_ignore_ascii_case("Bearer")
        && !token.is_empty()
        && !token.chars().any(char::is_whitespace))
    .then_some(token)
}

pub(super) fn claims_preview(
    snapshot: &adscope_protocol::PersonSecuritySnapshot,
    scopes: &[String],
    allowed_groups: &[String],
) -> serde_json::Value {
    let mut claims = serde_json::Map::new();
    claims.insert("sub".to_string(), json!(snapshot.person_id));
    if scopes.iter().any(|scope| scope == "profile") {
        if let Some(username) = &snapshot.username {
            claims.insert("preferred_username".to_string(), json!(username));
        }
        if let Some(name) = &snapshot.display_name {
            claims.insert("name".to_string(), json!(name));
        }
    }
    if scopes.iter().any(|scope| scope == "email")
        && let Some(email) = &snapshot.email
    {
        claims.insert("email".to_string(), json!(email));
    }
    if scopes.iter().any(|scope| scope == "groups") && !allowed_groups.is_empty() {
        let groups = snapshot
            .groups
            .iter()
            .filter(|group| allowed_groups.iter().any(|allowed| allowed == *group))
            .cloned()
            .collect::<Vec<_>>();
        claims.insert("groups".to_string(), json!(groups));
    }
    serde_json::Value::Object(claims)
}
