use std::{net::SocketAddr, path::PathBuf, time::Duration};

use adscope_issuer::{CLIENT_IP_HEADER, SESSION_TOKEN_HEADER, WORKLOAD_KEY_HEADER};
use anyhow::Context;
use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, State},
    http::{HeaderName, HeaderValue, Method, Request, StatusCode, header, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
    routing::get,
};
use reqwest::{Client, Url, redirect::Policy};
use tower::ServiceExt;
use tower_http::services::{ServeDir, ServeFile};

use crate::{
    config::{Config, PublicIssuer, WORKLOAD_KEY_ENV},
    responses::{forbidden_response, origin_forbidden_response, upstream_error_response},
};

fn allowed_origins(public_issuer: &PublicIssuer) -> Vec<String> {
    vec![public_issuer.origin().to_string()]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Login,
    Admin,
}

#[derive(Clone)]
struct Upstream {
    url: Url,
    workload_key: HeaderValue,
}

#[derive(Clone)]
pub struct AppState {
    client: Client,
    center: Upstream,
    allowed_origins: Vec<String>,
    login_enabled: bool,
    admin_enabled: bool,
    web_root: PathBuf,
}

impl AppState {
    pub fn new(config: &Config) -> anyhow::Result<Self> {
        let client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .context("failed to build upstream HTTP client")?;
        Ok(Self {
            client,
            center: upstream(
                config.center_url.clone(),
                &config.workload_key,
                WORKLOAD_KEY_ENV,
            )?,
            allowed_origins: allowed_origins(&config.public_issuer),
            login_enabled: config.login_enabled,
            admin_enabled: config.admin_enabled,
            web_root: config.web_root.clone(),
        })
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(health))
        .fallback(handle_request)
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    (StatusCode::OK, "ok\n")
}

pub fn gate_for_path(path: &str) -> Option<Gate> {
    if matches!(
        path,
        "/login"
            | "/authorize"
            | "/oauth2/authorize"
            | "/api/auth/login"
            | "/api/auth/reauth/password"
            | "/api/auth/reauth/webauthn/options"
            | "/api/auth/reauth/webauthn/complete"
            | "/api/oauth2/authorize/context"
    ) {
        Some(Gate::Login)
    } else if path == "/admin"
        || path.starts_with("/admin/")
        || path == "/api/admin"
        || path.starts_with("/api/admin/")
    {
        Some(Gate::Admin)
    } else {
        None
    }
}

pub(crate) fn is_center_path(path: &str) -> bool {
    path == "/api"
        || path.starts_with("/api/")
        || path == "/oauth2"
        || path.starts_with("/oauth2/")
        || path == "/.well-known"
        || path.starts_with("/.well-known/")
}

async fn handle_request(State(state): State<AppState>, request: Request<Body>) -> Response {
    let path = request.uri().path().to_string();
    if let Some(gate) = gate_for_path(&path) {
        let enabled = match gate {
            Gate::Login => state.login_enabled,
            Gate::Admin => state.admin_enabled,
        };
        if !enabled {
            return forbidden_response(gate, path.starts_with("/api/"));
        }
    }
    if let Some(response) = reject_cross_origin(&state, &request) {
        return response;
    }

    if !is_center_path(&path) {
        return serve_static(&state, request).await;
    }

    match forward(state, request).await {
        Ok(response) => response,
        Err(error) => {
            let (timeout, connect, body) = error
                .downcast_ref::<reqwest::Error>()
                .map(|error| (error.is_timeout(), error.is_connect(), error.is_body()))
                .unwrap_or_default();
            tracing::error!(timeout, connect, body, "upstream request failed");
            upstream_error_response(path.starts_with("/api/"))
        }
    }
}

fn reject_cross_origin(state: &AppState, request: &Request<Body>) -> Option<Response> {
    let state_changing = !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    let has_session = session_cookie_from_headers(request.headers()).is_some();
    let mut origins = request.headers().get_all(header::ORIGIN).iter();
    let origin = match (origins.next(), origins.next()) {
        (None, _) => None,
        (Some(value), None) => match value.to_str() {
            Ok(value) => Some(value),
            Err(_) => {
                return Some(origin_forbidden_response(
                    request.uri().path().starts_with("/api/"),
                ));
            }
        },
        (Some(_), Some(_)) => {
            return Some(origin_forbidden_response(
                request.uri().path().starts_with("/api/"),
            ));
        }
    };
    if state_changing && has_session && origin.is_none() {
        return Some(origin_forbidden_response(
            request.uri().path().starts_with("/api/"),
        ));
    }
    if let Some(origin) = origin
        && !state
            .allowed_origins
            .iter()
            .any(|allowed| allowed == origin)
    {
        return Some(origin_forbidden_response(
            request.uri().path().starts_with("/api/"),
        ));
    }
    None
}

async fn serve_static(state: &AppState, request: Request<Body>) -> Response {
    let service = ServeDir::new(&state.web_root)
        .append_index_html_on_directories(true)
        .fallback(ServeFile::new(state.web_root.join("index.html")));
    match service.oneshot(request).await {
        Ok(response) => {
            let (parts, body) = response.into_parts();
            Response::from_parts(parts, Body::new(body))
        }
        Err(error) => {
            tracing::error!(%error, "static file request failed");
            upstream_error_response(false)
        }
    }
}

async fn forward(state: AppState, request: Request<Body>) -> anyhow::Result<Response> {
    let center = &state.center;
    let method = request.method().clone();
    let uri = request.uri().clone();
    let path_and_query = uri
        .path_and_query()
        .map(|value| value.as_str())
        .unwrap_or("/");
    let upstream_url = center
        .url
        .join(path_and_query)
        .context("failed to build upstream URL")?;
    let client_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(address)| address.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let session_token = session_cookie_from_headers(request.headers());

    let mut upstream_request = state.client.request(method, upstream_url);
    for (name, value) in request.headers() {
        if name.as_str() == "host"
            || name.as_str() == WORKLOAD_KEY_HEADER
            || name.as_str() == SESSION_TOKEN_HEADER
            || name.as_str() == CLIENT_IP_HEADER
            || name.as_str() == "x-adscope-internal-key"
            || is_hop_by_hop(name)
        {
            continue;
        }
        upstream_request = upstream_request.header(name, value);
    }
    upstream_request = upstream_request.header(WORKLOAD_KEY_HEADER, &center.workload_key);
    upstream_request = upstream_request.header(CLIENT_IP_HEADER, client_ip);
    if let Some(token) = session_token {
        upstream_request = upstream_request.header(SESSION_TOKEN_HEADER, token);
    }
    let body = request.into_body();
    let response = upstream_request
        .body(reqwest::Body::wrap_stream(body.into_data_stream()))
        .send()
        .await
        .context("upstream request failed")?;

    let status = response.status();
    let headers = response.headers().clone();
    let body = Body::from_stream(response.bytes_stream());
    let mut proxied = Response::builder().status(status);
    for (name, value) in headers.iter() {
        if is_hop_by_hop(name) {
            continue;
        }
        proxied = proxied.header(name, value);
    }
    let mut response = proxied
        .body(body)
        .context("failed to build upstream response")?;
    if uri.path() == "/api" || uri.path().starts_with("/api/") {
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    Ok(response)
}

fn session_cookie_from_headers(headers: &axum::http::HeaderMap) -> Option<String> {
    for header in headers.get_all(header::COOKIE).iter() {
        let Ok(value) = header.to_str() else {
            continue;
        };
        for pair in value.split(';') {
            let pair = pair.trim();
            if let Some((name, value)) = pair.split_once('=')
                && name == "adscope_session"
                && !value.is_empty()
            {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn is_hop_by_hop(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

fn upstream(url: Url, workload_key: &str, label: &str) -> anyhow::Result<Upstream> {
    let workload_key = HeaderValue::from_str(workload_key)
        .with_context(|| format!("{label} must be a valid header value"))?;
    Ok(Upstream { url, workload_key })
}
