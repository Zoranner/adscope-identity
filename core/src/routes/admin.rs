use adscope_protocol::{
    AdminRole, Group, OrganizationalUnit, PasswordChangeResponse, SessionContext, User, UserStatus,
};
use adscope_store::{
    AuditEventInput, AuditEventRecord, DEFAULT_MANAGED_GROUP_ID_ATTRIBUTE,
    DEFAULT_PERSON_ID_ATTRIBUTE, DeleteOuOutcome, DomainPatch, DomainRecord, NewUserDirectory,
    PersonRoleRecord, UserCreateInput, UserCredentialInput, UserDirectoryPatch, UserListFilter,
    attribute_or_default,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    routing::{get, patch, post, put},
};
use chacha20poly1305::{
    XChaCha20Poly1305,
    aead::{KeyInit, OsRng},
};
use serde::{Deserialize, Serialize};

use super::valid_password;
use crate::{
    auth::{authorize_admin, require_csrf, syncer_key_hash},
    error::ApiError,
    state::AppState,
};

const DIRECTORY_ROLES: &[AdminRole] =
    &[AdminRole::DirectoryAdmin, AdminRole::IdentityPlatformAdmin];
const ALL_ADMIN_ROLES: &[AdminRole] = &[
    AdminRole::DirectoryAdmin,
    AdminRole::IdentityPlatformAdmin,
    AdminRole::ApplicationAdmin,
];
const IDENTITY_ADMIN_ROLES: &[AdminRole] = &[AdminRole::IdentityPlatformAdmin];

mod audit;
mod domains;
mod groups;
mod roles;
mod shared;
mod sync_domains;
mod users;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/session", get(roles::admin_session))
        .route(
            "/admin/roles",
            get(roles::list_roles).post(roles::assign_role),
        )
        .route(
            "/admin/roles/{person_id}/{role}",
            axum::routing::delete(roles::revoke_role),
        )
        .route("/admin/audit", get(audit::list_audit_events))
        .route(
            "/admin/domains",
            get(domains::list_domains).post(domains::create_domain),
        )
        .route("/admin/domains/{domain_id}", patch(domains::update_domain))
        .route(
            "/admin/domains/{domain_id}/syncer-key",
            post(domains::reset_domain_syncer_key),
        )
        .route("/admin/ous/tree", get(domains::list_organizational_units))
        .route("/admin/ous", post(domains::create_organizational_unit))
        .route(
            "/admin/ous/{ou_id}",
            patch(domains::update_organizational_unit).delete(domains::delete_organizational_unit),
        )
        .route(
            "/admin/users",
            get(users::list_users).post(users::create_user),
        )
        .route(
            "/admin/users/{person_id}",
            get(users::get_user)
                .patch(users::update_user)
                .delete(users::delete_user),
        )
        .route(
            "/admin/users/{person_id}/disable",
            post(users::disable_user),
        )
        .route("/admin/users/{person_id}/enable", post(users::enable_user))
        .route(
            "/admin/users/{person_id}/revoke-sessions",
            post(users::revoke_user_sessions),
        )
        .route(
            "/admin/users/{person_id}/password-reset",
            post(users::reset_user_password),
        )
        .route(
            "/admin/groups",
            get(groups::list_groups).post(groups::create_group),
        )
        .route(
            "/admin/groups/{group_id}",
            get(groups::get_group).patch(groups::update_group),
        )
        .route(
            "/admin/groups/{group_id}/members",
            put(groups::replace_group_members),
        )
        .route("/admin/sync/domains", get(sync_domains::list_sync_domains))
}
