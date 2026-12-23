use std::collections::BTreeMap;
use std::path::PathBuf;

use axum::{
    Json, Router,
    body::{Body, Bytes},
    http::{HeaderMap, Method, Request, StatusCode, Uri, header, header::CACHE_CONTROL},
    response::Response,
};
use http_body_util::BodyExt;
use reqwest::Url;
use serde_json::json;
use tower::ServiceExt;

use crate::config::{Config, ListenerTls, PublicIssuer, listener_tls};
use crate::routing::{AppState, Gate, gate_for_path, is_center_path, router};

const WORKLOAD_KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

#[test]
fn public_issuer_is_normalized_and_rejects_invalid_origins() {
    assert_eq!(
        PublicIssuer::parse("https://AUTH-A.EXAMPLE.COM.:443")
            .unwrap()
            .origin(),
        "https://auth-a.example.com"
    );
    assert_eq!(
        PublicIssuer::parse("https://AUTH-A.EXAMPLE.COM.:443")
            .unwrap()
            .host(),
        "auth-a.example.com"
    );
    for value in [
        "http://auth-a.example.com",
        "https://auth-a.example.com/path",
        "https://auth-a.example.com?query=value",
        "https://auth-a.example.com#fragment",
        "https://user@auth-a.example.com",
    ] {
        assert!(PublicIssuer::parse(value).is_err(), "{value}");
    }
}

#[test]
fn tls_files_must_be_configured_together() {
    assert_eq!(listener_tls(None, None).unwrap(), ListenerTls::Http);
    assert_eq!(
        listener_tls(Some("cert.pem".into()), Some("key.pem".into())).unwrap(),
        ListenerTls::Https {
            cert_file: "cert.pem".into(),
            key_file: "key.pem".into(),
        }
    );
    assert!(listener_tls(Some("cert.pem".into()), None).is_err());
    assert!(listener_tls(None, Some("key.pem".into())).is_err());
}

#[test]
fn routes_api_protocol_and_discovery_paths_to_center() {
    for path in [
        "/.well-known/openid-configuration",
        "/.well-known/jwks.json",
        "/oauth2/authorize",
        "/oauth2/token",
        "/api",
        "/api/me",
        "/api/auth/login",
        "/api/auth/logout",
        "/api/oauth2/authorize/context",
        "/api/admin/oidc/clients",
        "/api/admin/roles",
        "/api/syncer/sync",
    ] {
        assert!(is_center_path(path), "{path}");
    }
    for path in [
        "/",
        "/login",
        "/authorize",
        "/admin/clients",
        "/_nuxt/app.js",
    ] {
        assert!(!is_center_path(path), "{path}");
    }
}

#[test]
fn gates_login_and_admin_pages() {
    for path in [
        "/login",
        "/authorize",
        "/oauth2/authorize",
        "/api/auth/login",
        "/api/oauth2/authorize/context",
    ] {
        assert_eq!(gate_for_path(path), Some(Gate::Login), "{path}");
    }
    for path in ["/admin", "/admin/clients", "/api/admin/oidc/clients"] {
        assert_eq!(gate_for_path(path), Some(Gate::Admin), "{path}");
    }
    assert_eq!(gate_for_path("/api/me"), None);
}

async fn mock_upstream() -> (Url, tokio::task::JoinHandle<()>) {
    let app = Router::new().fallback(echo_request);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (Url::parse(&format!("http://{address}")).unwrap(), handle)
}

async fn echo_request(
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Json<serde_json::Value> {
    let mut header_map = BTreeMap::new();
    for (name, value) in headers.iter() {
        header_map
            .entry(name.as_str().to_string())
            .or_insert_with(Vec::new)
            .push(value.to_str().unwrap_or_default().to_string());
    }
    Json(json!({
        "method": method.as_str(),
        "path": uri.path_and_query().map(|value| value.as_str()).unwrap_or("/"),
        "headers": header_map,
        "body": String::from_utf8_lossy(&body),
    }))
}

fn test_web_root() -> PathBuf {
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adscope-portal-test-{suffix}"));
    std::fs::create_dir_all(root.join("_nuxt")).unwrap();
    std::fs::write(root.join("index.html"), "<main>Adscope Web Shell</main>").unwrap();
    std::fs::write(root.join("_nuxt").join("app.js"), "console.log('adscope')").unwrap();
    root
}

fn test_config(center_url: Url, login_enabled: bool, admin_enabled: bool) -> Config {
    Config {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        center_url,
        public_issuer: PublicIssuer::parse("https://auth-a.example.com").unwrap(),
        workload_key: WORKLOAD_KEY.to_string(),
        login_enabled,
        admin_enabled,
        tls: ListenerTls::Http,
        web_root: test_web_root(),
    }
}

async fn response_json(response: Response) -> serde_json::Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn forwards_center_paths_with_single_workload_key_and_session_headers() {
    let (upstream_url, handle) = mock_upstream().await;
    let config = test_config(upstream_url, true, true);
    let web_root = config.web_root.clone();
    let app = router(AppState::new(&config).unwrap());

    let core = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/me?view=full")
                .header("x-adscope-workload-key", "attacker")
                .header("x-adscope-internal-key", "attacker")
                .header("x-adscope-client-ip", "1.2.3.4")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(core.status(), StatusCode::OK);
    assert_eq!(
        core.headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let core = response_json(core).await;
    assert_eq!(core["path"], "/api/me?view=full");
    assert_eq!(
        core["headers"]["x-adscope-workload-key"],
        json!([WORKLOAD_KEY])
    );
    assert_eq!(core["headers"]["x-adscope-client-ip"], json!(["unknown"]));
    assert!(core["headers"].get("x-adscope-internal-key").is_none());

    let session = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::ORIGIN, "https://auth-a.example.com")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"username":"alice","password":"pw"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(session.status(), StatusCode::OK);
    let session = response_json(session).await;
    assert_eq!(
        session["headers"]["x-adscope-workload-key"],
        json!([WORKLOAD_KEY])
    );
    assert_eq!(session["method"], "POST");

    let oidc = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/openid-configuration")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(oidc.status(), StatusCode::OK);
    let oidc = response_json(oidc).await;
    assert_eq!(
        oidc["headers"]["x-adscope-workload-key"],
        json!([WORKLOAD_KEY])
    );

    let protected = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/me/password")
                .header(header::ORIGIN, "https://auth-a.example.com")
                .header(header::COOKIE, "adscope_session=opaque-token")
                .header("x-adscope-session-token", "attacker-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(protected.status(), StatusCode::OK);
    let protected = response_json(protected).await;
    assert_eq!(
        protected["headers"]["x-adscope-session-token"],
        json!(["opaque-token"])
    );

    handle.abort();
    std::fs::remove_dir_all(web_root).ok();
}

#[tokio::test]
async fn rejects_cross_origin_browser_writes() {
    let (upstream_url, handle) = mock_upstream().await;
    let config = test_config(upstream_url, true, true);
    let web_root = config.web_root.clone();
    let app = router(AppState::new(&config).unwrap());

    let wrong_origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/me/password")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::COOKIE, "adscope_session=opaque-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wrong_origin.status(), StatusCode::FORBIDDEN);

    let http_origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/me/password")
                .header(header::ORIGIN, "http://auth-a.example.com")
                .header(header::COOKIE, "adscope_session=opaque-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(http_origin.status(), StatusCode::FORBIDDEN);

    let missing_origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/me/password")
                .header(header::COOKIE, "adscope_session=opaque-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_origin.status(), StatusCode::FORBIDDEN);

    let cross_site_login = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cross_site_login.status(), StatusCode::FORBIDDEN);

    handle.abort();
    std::fs::remove_dir_all(web_root).ok();
}

#[tokio::test]
async fn disabled_gates_and_static_pages_are_served_without_upstreams() {
    let (upstream_url, handle) = mock_upstream().await;
    let web_root = test_web_root();
    let login_disabled = Config {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        center_url: upstream_url.clone(),
        public_issuer: PublicIssuer::parse("https://auth-a.example.com").unwrap(),
        workload_key: WORKLOAD_KEY.to_string(),
        login_enabled: false,
        admin_enabled: true,
        tls: ListenerTls::Http,
        web_root: web_root.clone(),
    };
    let response = router(AppState::new(&login_disabled).unwrap())
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&body).contains("登录入口已关闭"));

    let enabled = test_config(upstream_url, true, true);
    let app = router(AppState::new(&enabled).unwrap());
    let page = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/admin/clients")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let body = page.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&body).contains("Adscope Web Shell"));

    let asset = app
        .oneshot(
            Request::builder()
                .uri("/_nuxt/app.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(asset.status(), StatusCode::OK);

    handle.abort();
    std::fs::remove_dir_all(web_root).ok();
    std::fs::remove_dir_all(enabled.web_root).ok();
}
