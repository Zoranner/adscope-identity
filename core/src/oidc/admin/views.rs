use super::*;

#[derive(Debug, Serialize)]
pub(super) struct ClientView {
    id: String,
    issuer: String,
    application_id: Option<String>,
    client_id: String,
    name: String,
    client_type: String,
    redirect_uris: Vec<String>,
    post_logout_redirect_uris: Vec<String>,
    backchannel_logout_uri: Option<String>,
    allowed_scopes: Vec<String>,
    allowed_resources: Vec<String>,
    allowed_groups: Vec<String>,
    allow_refresh: bool,
    can_introspect: bool,
    trust_level: String,
    trust_version: u64,
    enabled: bool,
    created_at: i64,
    updated_at: i64,
}

impl From<ClientRecord> for ClientView {
    fn from(client: ClientRecord) -> Self {
        Self {
            id: client.id,
            issuer: client.issuer,
            application_id: client.application_id,
            client_id: client.client_id,
            name: client.name,
            client_type: client.client_type,
            redirect_uris: client.redirect_uris,
            post_logout_redirect_uris: client.post_logout_redirect_uris,
            backchannel_logout_uri: client.backchannel_logout_uri,
            allowed_scopes: client.allowed_scopes,
            allowed_resources: client.allowed_resources,
            allowed_groups: client.allowed_groups,
            allow_refresh: client.allow_refresh,
            can_introspect: client.can_introspect,
            trust_level: client.trust_level,
            trust_version: client.trust_version,
            enabled: client.enabled,
            created_at: client.created_at,
            updated_at: client.updated_at,
        }
    }
}
