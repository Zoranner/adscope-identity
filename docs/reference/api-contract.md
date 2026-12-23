# API 契约

所有 API 经本城 Portal 转发到唯一中心服务 Core。浏览器接口使用当前 issuer 的 `adscope_session` Cookie；OAuth/OIDC 协议端点按协议规则校验客户端、PKCE 和 Token；公共元数据仍要求 Portal 注入工作负载凭据。响应失败统一使用 JSON `{"error":"<code>"}`；Token、授权和协议端点的详细字段见[OIDC 统一登录接入](oidc-integration.md)。

## 浏览器会话 API（中心服务会话模块）

Portal 将 `/api/auth/*` 转发到 Core；Core 使用 `x-adscope-workload-key` 确定 issuer，并在同一进程内校验凭据、创建会话和写审计。

| 方法与路径 | 请求 | 响应 |
| --- | --- | --- |
| `POST /api/auth/login` | `{ "username", "password" }` | `{ authenticated, person_id, issuer, csrf_token, auth_time, acr, amr }` + `adscope_session` Cookie；不返回会话令牌 |
| `POST /api/auth/logout` | 空；要求 `x-adscope-csrf-token` | `204` 并清除 Cookie |
| `GET /api/auth/session` | — | 当前会话元数据；未登录返回 `401 {"authenticated":false}` 并清除 Cookie |
| `POST /api/auth/reauth/password` | `{ "password" }` + CSRF | 新会话元数据；CSRF 轮换 |
| `POST /api/auth/reauth/webauthn/options` | 空 + CSRF | `{ challenge_id, publicKey }` |
| `POST /api/auth/reauth/webauthn/complete` | assertion 字段 + CSRF | 新会话元数据，`acr=webauthn`；CSRF 轮换 |
| `POST /api/auth/unlock` | `{ "username", "ip" }` + CSRF；需管理员角色与最近 15 分钟 WebAuthn | `204`，清除指定用户名（及可选 IP）的登录锁定 |

会改变状态的浏览器请求必须带同源 `Origin`（Portal 校验）和当前 `csrf_token`（Core 校验）。登录失败使用统一的 `401`；触发限流返回 `429 {"error":"rate_limited"}`。

## 用户与目录管理 API（中心服务身份与目录模块）

Portal 将 `/api/me/*`、`/api/admin/*`、`/api/syncer/*` 转发到 Core。

### 普通用户

| 方法与路径 | 请求 / 响应 |
| --- | --- |
| `GET /api/me` | 返回当前用户资料（含 `security_version`） |
| `PATCH /api/me/contact` | `{ email, mobile, telephone }`，返回更新后资料与 `directory_revision`；需 CSRF |
| `POST /api/me/password` | `{ current_password, new_password }`；需 CSRF；成功后递增安全版本并撤销全部会话 |
| `GET /api/me/webauthn/credentials` | `{ credentials: [{ credential_id, name, sign_count, created_at, last_used_at }] }` |
| `POST /api/me/webauthn/register/options` | 返回 `{ challenge_id, publicKey }`；需 CSRF |
| `POST /api/me/webauthn/register/complete` | `{ challenge_id, credential_id, client_data_json, attestation_object, name? }`；需 CSRF |
| `DELETE /api/me/webauthn/credentials/{credential_id}` | `204`；需 CSRF；成功后递增安全版本并撤销全部会话 |

### 管理接口

管理接口要求有效会话、Core 中分配的管理员角色，以及最近 15 分钟内完成的 WebAuthn 重新认证；所有写操作还需 CSRF。

- 角色：`GET /api/admin/session`（返回当前人员角色与 CSRF）、`GET/POST /api/admin/roles`、`DELETE /api/admin/roles/{person_id}/{role}?scope_id=...`。
- 审计：`GET /api/admin/audit?limit=100`。
- 域：`GET/POST /api/admin/domains`、`PATCH /api/admin/domains/{domain_id}`、`POST /api/admin/domains/{domain_id}/syncer-key`。
- 组织单元：`GET /api/admin/ous/tree`、`POST /api/admin/ous`、`PATCH/DELETE /api/admin/ous/{ou_id}`。
- 用户：`GET/POST /api/admin/users`、`GET/PATCH/DELETE /api/admin/users/{person_id}`、`POST /api/admin/users/{person_id}/disable|enable|revoke-sessions|password-reset`。
- 组：`GET/POST /api/admin/groups`、`GET/PATCH /api/admin/groups/{group_id}`、`PUT /api/admin/groups/{group_id}/members`。
- 同步状态：`GET /api/admin/sync/domains`。

角色：`directory_admin`（目录、域、用户、组）、`identity_platform_admin`（全部管理面与角色）、`application_admin`（仅被分配应用的 issuer 客户端，`scope_id` 为应用记录 ID）。

管理员写入的用户停用、删除、密码重置或“撤销全部会话”会递增安全版本并触发会话撤销；目录、组、域与角色变更与审计记录在同一事务提交。

### Syncer

`POST /api/syncer/sync` 与 `POST /api/syncer/confirm` 使用 `x-adscope-syncer-key`，按域标识匹配并执行分页目录/凭据同步，不依赖 OIDC。

## OIDC 管理 API（中心服务 OIDC 模块）

`/api/admin/oidc/*` 由 Portal 转发到 Core，要求管理会话、WebAuthn 重新认证与 CSRF；每次写操作与审计同事务提交。应用管理需要身份平台管理员；issuer 客户端可由身份平台管理员或对应应用管理员管理。

| 方法与路径 | 说明 |
| --- | --- |
| `GET /api/admin/oidc/issuers` | 当前配置的 issuer 列表 |
| `GET/POST /api/admin/oidc/applications` | 列出或创建应用 `{name}` |
| `GET /api/admin/oidc/clients?application_id=...` | 列出 issuer 客户端（不返回秘密） |
| `POST /api/admin/oidc/clients` | 创建客户端：`issuer`、`application_id`、`name`、`client_type`、`redirect_uris`、`post_logout_redirect_uris`、`backchannel_logout_uri`、`allowed_scopes`、`allowed_resources`、`allowed_groups`、`allow_refresh`、`can_introspect`、`trust_level`、`enabled`；返回客户端与一次性 `client_secret` |
| `PATCH /api/admin/oidc/clients/{id}` | 更新客户端配置；`id` 为记录 ID，不是 `client_id` |
| `POST /api/admin/oidc/clients/{id}/rotate-secret` | 生成新秘密并返回一次明文；旧秘密成为 next |
| `POST /api/admin/oidc/clients/{id}/retire-next-secret` | 停用旧秘密，仅保留当前秘密 |
| `GET /api/admin/oidc/keys?issuer=...` | 列出签名密钥（公钥 JWK、状态与时间） |
| `POST /api/admin/oidc/keys/rotate` | 为 issuer 创建 `pending` 密钥并发布到 JWKS |
| `POST /api/admin/oidc/keys/action` | `{issuer,kid,action}`，`activate`/`retire`/`revoke`；未满足等待时间返回 `409` |
| `POST /api/admin/oidc/keys/reencrypt` | 使用当前主根密钥重新加密全部签名私钥 |
| `GET /api/admin/oidc/audit?limit=100` | OIDC 审计查询 |

用户同意查询/撤销：`GET /api/oauth2/consents`、`DELETE /api/oauth2/consents/{client_id}`（需当前会话与 CSRF）。

## 内部接口

身份、会话与 OIDC 模块在 Core 进程内直接调用，不存在 `/internal/*` HTTP 接口或内部服务密钥；访问 `/internal/*` 返回 `404`。Back-Channel Logout 由中心后台维护循环投递，不对外暴露手动 drain 接口。

## 请求头约定

- `x-adscope-workload-key`：Portal 向 Core 声明本 issuer 的入口关系，Core 按常量时间比较反查 issuer。
- `x-adscope-session-token`：Portal 从 `adscope_session` Cookie 提取后传给 Core；Core 不直接读取浏览器 Cookie。
- `x-adscope-csrf-token`：当前会话绑定的 CSRF 令牌。
- `x-adscope-client-ip`：Portal 注入的连接来源 IP，用于登录与协议端点限流。
- `x-adscope-syncer-key`：Syncer 访问 `/api/syncer/*` 的域级凭据；Portal 丢弃客户端提交的同名头。
- `x-adscope-internal-key`：已废弃的旧内部密钥；Portal 仍丢弃客户端提交的值，Core 不使用。

直接访问公共 Core 地址上的 `/.well-known/*`、`/oauth2/*`、`/api/oauth2/*`、`/api/auth/*` 或 `/api/admin/oidc/*`，在缺少有效 `x-adscope-workload-key` 时返回 `404`；Core 不是 issuer。
