# 数据模型

中心服务独占一个 PostgreSQL 数据库，`crates/store` 通过唯一的 `initialize_schema` 初始化全部表和索引。表按身份与目录、会话、OIDC 三个领域组织，共用一张只追加的 `audit_events`；会话撤销与 OIDC 授权、Token 撤销在同一数据库事务内完成。不存在独立服务的数据库、跨服务 outbox 或内部 HTTP 数据交换。

## 身份与目录

| 表 | 主要字段 | 说明 |
| --- | --- | --- |
| `sync_metadata` | `key` PK、`directory_revision`、`credential_revision` | 身份目录与凭据通道的全局 revision |
| `organizational_units` | `id` PK、`name`、`parent_id`、`changed_revision` | 组织树 |
| `users` | `person_id` PK、`username` UNIQUE、`display_name`、`surname`、`given_name`、`email`、`mobile`、`telephone`、`organizational_unit_id`、`status`、`changed_revision` | 人员与目录属性；`person_id` 不可变、不复用 |
| `user_credentials` | `person_id` PK、`password_ciphertext`、`password_verifier`、`changed_revision` | 当前密码材料；历史不保留 |
| `deleted_users` | `person_id` PK、`changed_revision` | 删除占用事实，防止 `person_id` 复用 |
| `groups` | `id` PK、`name`、`organizational_unit_id`、`member_person_ids`、`changed_revision` | 组成员引用 `person_id` |
| `domains` | `id` PK、`name`、`enabled`、`mirror_root_dn`、`quarantine_ou_dn`、`upn_suffix`、`person_id_attribute`、`managed_group_id_attribute`、`connector_key_hash`、`applied_directory_revision`、`applied_credential_revision` | AD 域与 Syncer 配置；`connector_key_hash` 保存域 syncer key 摘要 |
| `person_security` | `person_id` PK、`security_version` | 只增不减；删除人员后仍保留 |
| `person_roles` | `person_id`、`role`、`scope_id` | 目录管理员、身份平台管理员、应用管理员（应用范围） |
| `webauthn_credentials` | `credential_id` PK、`person_id`、`name`、`public_key`、`sign_count`、`created_at`、`last_used_at` | P-256 公钥与计数器 |
| `webauthn_challenges` | `challenge_id` PK、`person_id`、`issuer`、`purpose`、`challenge`、`expires_at`、`used_at` | 一次性挑战，绑定人员、issuer、用途 |

`security_version` 在新建人员时初始化为 1；停用、删除、改密/重置密码、移除 WebAuthn 凭据以及管理员显式撤销全部会话时在业务事务内递增。重新启用不回退版本。

## 会话

| 表 | 主要字段 | 说明 |
| --- | --- | --- |
| `sessions` | `sid` PK、`token_hash` UNIQUE、`issuer`、`person_id`、`auth_time`、`last_seen_at`、`idle_expires_at`、`absolute_expires_at`、`security_version`、`acr`、`amr`、`csrf_token`、`revoked_at` | 只存令牌 SHA-256 摘要；Cookie 只保存不透明令牌 |
| `login_limits` | `limit_key` PK、`failed_count`、`window_started_at`、`locked_until` | 按 issuer、用户名和来源 IP 跨副本共享 |

会话默认空闲 1 小时、绝对 12 小时；重新认证更新 `auth_time`、`acr`、`amr` 并轮换 CSRF，不延长绝对期限。会话令牌摘要使用 SHA-256；同一 `sid` 只能属于一个 issuer。`revoke_session_with_oidc` 与 `revoke_all_for_person_with_oidc` 在同一个 PostgreSQL 事务中撤销会话、关联 `grants`、`refresh_tokens`、`access_tokens`，写入审计并插入 `backchannel_tasks`。

## OIDC

| 表 | 主要字段 | 说明 |
| --- | --- | --- |
| `applications` | `id`、`name`、`created_at` | 依赖方应用，对应一个稳定应用 |
| `issuer_clients` | `(issuer, client_id)` UNIQUE、`application_id`、`name`、`client_type`、`redirect_uris`、`post_logout_redirect_uris`、`backchannel_logout_uri`、`allowed_scopes`、`allowed_resources`、`allowed_groups`、`allow_refresh`、`can_introspect`、`trust_level`、`trust_version`、`enabled` | 每个 issuer 独立客户端；回调与 scope 精确配置 |
| `client_secrets` | `(issuer, client_id, secret_hash)` PK、`state`（current/next/retired）、时间 | 只保存秘密摘要；支持平滑轮换 |
| `consents` | `(issuer, person_id, client_id)` PK、`scopes`、`trust_version`、`granted_at`、`revoked_at` | 同意绑定 issuer、客户端、人员和 scope |
| `authorization_requests` | `request_id` PK、issuer、客户端、回调、scope、state、nonce、PKCE、resource、会话 `sid`、`person_id`、CSRF、有效期、使用时间 | 待确认的授权请求 |
| `authorization_codes` | `code_hash` PK、issuer、客户端、人员、会话、回调、scope、nonce、PKCE、resource、`security_version`、ACR/AMR、有效期、使用时间 | 单次有效（默认 120 秒） |
| `grants` | `grant_id` PK、issuer、客户端、人员、会话 `sid`、scope、resource、`security_version`、来源授权码摘要、ACR/AMR、创建时间、撤销时间 | 一次授权链的根 |
| `refresh_tokens` | `token_hash` PK、`grant_id`、issuer、客户端、状态、签发时间、空闲/绝对过期、使用时间、替换 token 摘要 | 每次刷新轮换；旧值复用到授权撤销 |
| `access_tokens` | `jti` PK、`grant_id`、issuer、客户端、人员、scope、audience、签发/过期/撤销时间 | 支持撤销与 introspection 实时判断 |
| `issuer_signing_keys` | `(issuer, kid)` PK、状态、公钥 JWK、加密私钥、`root_key_id`、时间字段 | 每 issuer 唯一 active 签名密钥（部分唯一索引） |
| `backchannel_tasks` | `id`、issuer、客户端、`sid`、人员、logout token、目标 URI、尝试次数、下次尝试时间、送达时间、错误 | 每个 `(issuer, client_id, sid)` 一条，持久重试 |
| `rate_limits` | `limit_key` PK、`window_started_at`、`request_count` | 按客户端与来源 IP 的持久限流计数 |

## 统一审计

| 表 | 主要字段 | 说明 |
| --- | --- | --- |
| `audit_events` | `id` PK、`occurred_at`、`issuer`、`actor_person_id`、`actor_client_id`、`action`、`outcome`、`reason_code`、`correlation_id`、`target`、`metadata` | 中心服务所有模块共用一张只追加审计表；不含密码、秘密、Token 或 Cookie |

高风险状态变更（角色、客户端、密钥、授权、用户安全状态、会话撤销）与审计记录在同一事务提交；审计写入失败时操作失败。

## 状态轴

- 授权请求：待确认 → 已批准/已拒绝/过期。
- 授权码：有效 → 已兑换/过期/重放失效。
- 授权：有效 ↔ 撤销；refresh 轮换后旧值进入 used，复用触发整个授权撤销。
- refresh token：current → used → revoked/过期。
- 签名密钥：pending → active → retiring → retired；任一非 revoked 状态可直接进入 revoked，active 被撤销时立即创建新 active 密钥。
- 客户端秘密：current ↔ next → retired。
- Back-Channel Logout 任务：待发送 → 重试中 → 已送达。

## 约束与清理

- 授权码兑换、refresh 轮换与复用检测、同意变更、客户端停用/范围变化、密钥切换、会话与授权撤销都在数据库事务与唯一约束内完成。
- 不能存在两个 `active` 签名密钥；每个 issuer 独立密钥与 JWKS。
- 维护任务每 5 秒运行一次：清理超过保留期的授权请求、授权码、access token、refresh token、限流窗口、已送达任务和已撤销或过期的会话；清理不改变未过期或未送达状态。
