use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use adscope_core::{AppState, CoreConfig, IdentityApi, OidcRevoker, SessionApi, build_router};
use adscope_issuer::IssuerRegistry;
use adscope_protocol::{
    AdminRole, PasswordVerificationResult, PersonSecuritySnapshot, SessionContext,
};
use adscope_store::{
    Repository, oidc::BackchannelTaskRecord, oidc::OidcStore, session::SessionStore,
};
use async_trait::async_trait;
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, Request, StatusCode, header},
    routing::post,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use http_body_util::BodyExt;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;
use tower::ServiceExt;
use url::Url;
const ISSUER_A: &str = "https://auth-a.example.com";
const ISSUER_B: &str = "https://auth-b.example.com";
const PORTAL_KEY_A: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const PORTAL_KEY_B: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const ADMIN_TOKEN: &str = "admin-session-token";
const ADMIN_SID: &str = "admin-sid";
const ADMIN_CSRF: &str = "admin-csrf";
const SESSION_A: &str = "alice-session-a";
const SESSION_A2: &str = "alice-session-a2";
const SESSION_A3: &str = "alice-session-a3";
const SESSION_B: &str = "alice-session-b";
const SID_A: &str = "sid-a";
const SID_A2: &str = "sid-a2";
const SID_A3: &str = "sid-a3";
const SID_B: &str = "sid-b";

mod assertions;
mod flow;
mod http;
mod mocks;
mod stage_auth_code;
mod stage_clients;
mod stage_cross_issuer;
mod stage_introspection;
mod stage_key_rotation;
mod stage_logout;
mod stage_policy;
mod stage_public_client;
mod stage_refresh;
mod stage_rollover;
mod stage_secret_rotation;

use assertions::*;
use flow::Flow;
use http::*;
use mocks::*;

pub async fn run_flow() {
    let mut flow = Flow::setup().await;
    flow.stage_clients().await;
    flow.stage_auth_code().await;
    flow.stage_refresh().await;
    flow.stage_introspection().await;
    flow.stage_public_client().await;
    flow.stage_cross_issuer().await;
    flow.stage_logout().await;
    flow.stage_key_rotation().await;
    flow.stage_policy().await;
    flow.stage_secret_rotation().await;
    flow.stage_rollover().await;
}
