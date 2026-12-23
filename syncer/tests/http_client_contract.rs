use adscope_protocol::{
    CredentialBatch, DirectoryBatch, SyncChannel, SyncerConfirmRequest, SyncerSyncRequest,
};
use adscope_syncer::{ControlPlaneClient, HttpControlPlaneClient};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::Duration;

const HTTP_TIMEOUT: Duration = Duration::from_secs(1);

#[test]
fn http_control_plane_client_builds_endpoints_from_trailing_slash_base_url() {
    let client =
        HttpControlPlaneClient::new("http://127.0.0.1:8080/", "syncer-a-key", HTTP_TIMEOUT)
            .unwrap();

    assert_eq!(
        client.endpoint("/api/syncer/sync"),
        "http://127.0.0.1:8080/api/syncer/sync"
    );
    assert_eq!(
        client.endpoint("api/syncer/confirm"),
        "http://127.0.0.1:8080/api/syncer/confirm"
    );
}

#[tokio::test]
async fn http_control_plane_client_posts_sync_request_with_syncer_key() {
    let server = OneShotHttpServer::start(
        r#"{"directory":{"server_revision":0,"batch_revision":0,"organizational_units":[],"organizational_unit_dns":{},"users":[],"groups":[],"has_more":false},"credentials":{"server_revision":0,"batch_revision":0,"credentials":[],"has_more":false},"directory_config":{"domain_id":"domain-a","mirror_root_dn":"OU=Mirror,DC=example,DC=com","quarantine_ou_dn":"OU=Quarantine,DC=example,DC=com","upn_suffix":"example.com","person_id_attribute":"extensionAttribute1","managed_group_id_attribute":"adminDescription"}}"#,
    )
    .await;
    let client =
        HttpControlPlaneClient::new(server.base_url(), "syncer-a-key", HTTP_TIMEOUT).unwrap();

    let response = client
        .sync(SyncerSyncRequest {
            domain_id: "domain-a".to_string(),
            applied_directory_revision: 3,
            applied_credential_revision: 7,
            rebuild_directory: true,
            rebuild_credentials: false,
        })
        .await
        .unwrap();

    let request = server.request().await;
    assert!(request.starts_with("POST /api/syncer/sync HTTP/1.1"));
    assert!(request.contains("x-adscope-syncer-key: syncer-a-key"));
    assert!(!request.contains("x-adss-connector-key:"));
    assert!(request.contains(r#""applied_directory_revision":3"#));
    assert!(request.contains(r#""applied_credential_revision":7"#));
    assert!(request.contains(r#""rebuild_directory":true"#));
    assert!(request.contains(r#""rebuild_credentials":false"#));
    assert_eq!(response.directory, empty_directory_batch());
    assert_eq!(response.credentials, empty_credential_batch());
}

#[tokio::test]
async fn http_control_plane_client_returns_err_for_sync_non_success_status() {
    let server = OneShotHttpServer::start_with_status(503, r#"{"error":"unavailable"}"#).await;
    let client =
        HttpControlPlaneClient::new(server.base_url(), "syncer-a-key", HTTP_TIMEOUT).unwrap();

    let result = client.sync(sync_request()).await;

    assert!(result.is_err());
    let _ = server.request().await;
}

#[tokio::test]
async fn http_control_plane_client_returns_err_for_sync_bad_json() {
    let server = OneShotHttpServer::start("not-json").await;
    let client =
        HttpControlPlaneClient::new(server.base_url(), "syncer-a-key", HTTP_TIMEOUT).unwrap();

    let result = client.sync(sync_request()).await;

    assert!(result.is_err());
    let _ = server.request().await;
}

#[tokio::test]
async fn http_control_plane_client_posts_confirm_request_with_syncer_key() {
    let server = OneShotHttpServer::start(r#"{"accepted":true}"#).await;
    let client =
        HttpControlPlaneClient::new(server.base_url(), "syncer-a-key", HTTP_TIMEOUT).unwrap();

    let response = client
        .confirm(SyncerConfirmRequest {
            domain_id: "domain-a".to_string(),
            channel: SyncChannel::Credential,
            target_revision: 11,
            success: true,
            error_code: None,
        })
        .await
        .unwrap();

    let request = server.request().await;
    assert!(request.starts_with("POST /api/syncer/confirm HTTP/1.1"));
    assert!(request.contains("x-adscope-syncer-key: syncer-a-key"));
    assert!(!request.contains("x-adss-connector-key:"));
    assert!(request.contains(r#""channel":"credential""#));
    assert!(request.contains(r#""target_revision":11"#));
    assert!(request.contains(r#""success":true"#));
    assert!(response.accepted);
}

#[tokio::test]
async fn http_control_plane_client_returns_err_for_confirm_non_success_status() {
    let server = OneShotHttpServer::start_with_status(401, r#"{"error":"unauthorized"}"#).await;
    let client =
        HttpControlPlaneClient::new(server.base_url(), "syncer-a-key", HTTP_TIMEOUT).unwrap();

    let result = client.confirm(confirm_request()).await;

    assert!(result.is_err());
    let _ = server.request().await;
}

#[tokio::test]
async fn http_control_plane_client_returns_err_for_confirm_bad_json() {
    let server = OneShotHttpServer::start("not-json").await;
    let client =
        HttpControlPlaneClient::new(server.base_url(), "syncer-a-key", HTTP_TIMEOUT).unwrap();

    let result = client.confirm(confirm_request()).await;

    assert!(result.is_err());
    let _ = server.request().await;
}

#[tokio::test]
async fn http_control_plane_client_times_out_when_server_does_not_respond() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (_stream, _) = listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
    });
    let client = HttpControlPlaneClient::new(
        format!("http://{address}"),
        "syncer-a-key",
        Duration::from_millis(50),
    )
    .unwrap();

    let error = client.sync(sync_request()).await.unwrap_err();

    assert!(
        error
            .downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_timeout)
    );
    server.abort();
}
struct OneShotHttpServer {
    base_url: String,
    request: tokio::task::JoinHandle<String>,
}

impl OneShotHttpServer {
    async fn start(response_body: &'static str) -> Self {
        Self::start_with_status(200, response_body).await
    }

    async fn start_with_status(status: u16, response_body: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let request = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0; 8192];
            let bytes_read = stream.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..bytes_read]).to_string();
            let response = format!(
                "HTTP/1.1 {} {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                status,
                reason_phrase(status),
                response_body.len(),
                response_body
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            request
        });

        Self {
            base_url: format!("http://{address}"),
            request,
        }
    }

    fn base_url(&self) -> String {
        self.base_url.clone()
    }

    async fn request(self) -> String {
        self.request.await.unwrap()
    }
}

fn sync_request() -> SyncerSyncRequest {
    SyncerSyncRequest {
        domain_id: "domain-a".to_string(),
        applied_directory_revision: 3,
        applied_credential_revision: 7,
        rebuild_directory: false,
        rebuild_credentials: false,
    }
}

fn confirm_request() -> SyncerConfirmRequest {
    SyncerConfirmRequest {
        domain_id: "domain-a".to_string(),
        channel: SyncChannel::Directory,
        target_revision: 5,
        success: true,
        error_code: None,
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        401 => "Unauthorized",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn empty_directory_batch() -> DirectoryBatch {
    DirectoryBatch {
        server_revision: 0,
        batch_revision: 0,
        organizational_units: Vec::new(),
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: false,
    }
}

fn empty_credential_batch() -> CredentialBatch {
    CredentialBatch {
        server_revision: 0,
        batch_revision: 0,
        credentials: Vec::new(),
        has_more: false,
    }
}
