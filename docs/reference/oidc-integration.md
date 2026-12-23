# OIDC 统一登录接入

## Issuer 与发现

每个依赖方按用户实际到达的城市入口使用对应 issuer（例如 `https://auth-a.example.com`）。同一公开 origin 的多个 Portal 副本共用同一个 issuer。公共 Core 地址不是 issuer，直接访问其 OIDC 路径返回 `404`。

```text
GET https://auth-a.example.com/.well-known/openid-configuration
GET https://auth-a.example.com/.well-known/jwks.json
```

Discovery 返回本 issuer 的 `authorization_endpoint`、`token_endpoint`、`userinfo_endpoint`、`jwks_uri`、`revocation_endpoint`、`introspection_endpoint` 和 `end_session_endpoint`，并声明支持 Back-Channel Logout 与 `sid`。只支持 RS256、Authorization Code、PKCE S256 与 `response_mode=query`。

## 客户端登记

管理员在 Portal `/admin/clients`（或 OIDC 管理接口）登记应用（Application）和 issuer 客户端。一个应用可以在三个 issuer 分别登记，每个 issuer 客户端拥有独立的 `client_id`、密钥、回调地址、scope、资源、组映射和授权状态。

- 客户端类型：`confidential`（`client_secret_basic` / `client_secret_post`）或 `public`（`none` + PKCE）。
- Redirect URI 与退出回跳地址精确匹配，不接受通配符；普通客户端使用 HTTPS，公共桌面客户端可使用 `http://127.0.0.1` 或 `http://[::1]`。
- 标准 scope：`openid`（必选）、`profile`、`email`、`groups`、`offline_access`。
- `allowed_resources` 是可申请的 access token audience；默认 audience 为 `{issuer}/oauth2/userinfo`。
- `allowed_groups` 明确声明可输出的组标识；未登记时即使请求 `groups` 也不返回组声明。
- `trust_level=standard` 需要用户同意；`trusted` 跳过同意页。修改 scope 或信任级别会递增 `trust_version` 并撤销旧的授权与 refresh token。
- 客户端秘密只在创建或轮换时显示一次，数据库仅保存 SHA-256 摘要；支持 current/next/retired 并行切换。

## 授权码 + PKCE 流程

1. 生成高熵 `state`、`nonce`、`code_verifier`，计算 `code_challenge = BASE64URL(SHA256(code_verifier))`。
2. 浏览器跳转到：

```text
https://auth-a.example.com/oauth2/authorize?
  response_type=code&
  client_id=<client_id>&
  redirect_uri=<exact-registered-uri>&
  scope=openid%20profile%20email%20groups%20offline_access&
  state=<state>&
  nonce=<nonce>&
  code_challenge=<challenge>&
  code_challenge_method=S256
```

3. 未登录或 `prompt=login` / `max_age` / `acr_values=webauthn` 要求重新认证时，Portal 跳转到 `/login` 并在完成后返回授权请求。
4. 首次授权或 scope 扩大时显示确认页 `/authorize?request_id=...`；确认后 Core 重定向回 `redirect_uri?code=...&state=...`。
5. 后端使用授权码兑换 Token：

```text
POST https://auth-a.example.com/oauth2/token
Content-Type: application/x-www-form-urlencoded
Authorization: Basic base64(client_id:client_secret)

grant_type=authorization_code&
code=<code>&
redirect_uri=<exact-registered-uri>&
code_verifier=<code_verifier>
```

public client 不发送 `Authorization`，改为在表单提交 `client_id`。

## Token 与声明

Token 响应包含 `access_token`、`token_type=Bearer`、`expires_in`、`id_token`（`openid` scope 时）和实际 `scope`；满足 `allow_refresh` 且请求 `offline_access` 时包含 `refresh_token`。

- **ID Token（RS256）**：`iss`、`sub`（`person_id`）、`aud`（`client_id`）、`exp`、`iat`、`auth_time`、`nonce`、`acr`、`amr`、`sid`，按 scope 附带 `preferred_username`、`name`、`email`、`groups`。
- **access token（RS256）**：`iss`、`sub`、`aud`、`exp`、`iat`、`client_id`、`scope`、`jti`、`sid`；有效期默认 300 秒。
- ID Token 只表达登录身份，不作为业务 API 凭据。资源服务使用 access token 的 `aud` 与本服务登记资源匹配，并通过 introspection 或 UserInfo 获取实时状态。
- 登录使用 Discovery 获取 JWKS 并按 `kid` 选择公钥验证签名，校验 `iss`、`aud`、`exp` 与 `nonce`。

## Refresh Token

```text
POST https://auth-a.example.com/oauth2/token
grant_type=refresh_token&
refresh_token=<refresh_token>&
[scope=<缩小的scope>]
```

每次刷新轮换 refresh token；旧 refresh token 再次出现时，整个授权链立即撤销并记录审计。refresh 默认空闲 30 天、绝对 90 天，且每次刷新都校验客户端、授权、会话、人员状态与安全版本。可用 `offline_access` 申请，是否签发由客户端 `allow_refresh` 控制。

## UserInfo

`GET` 或 `POST https://auth-a.example.com/oauth2/userinfo`，使用 `Authorization: Bearer <access_token>`。返回 `sub` 及按 scope 与客户端映射过滤后的声明；已删除、停用、安全版本变化或会话撤销时返回 `401 invalid_token`。

## Token 撤销与 Introspection

```text
POST https://auth-a.example.com/oauth2/revoke
Content-Type: application/x-www-form-urlencoded
Authorization: Basic base64(client_id:client_secret)

token=<token>
```

撤销 refresh token 同时撤销对应授权与派生 Token；撤销 access token 使其在 UserInfo 和 introspection 立即失效。未知或不属于该客户端的 Token 返回 `200`。

```text
POST https://auth-a.example.com/oauth2/introspect
Content-Type: application/x-www-form-urlencoded
Authorization: Basic base64(resource_server_client_id:client_secret)

token=<token>
```

调用方必须是 confidential 且 `can_introspect=true`，且只能查询 audience 与自身 `client_id` 或 `allowed_resources` 匹配的 Token；越权返回 `401`。返回 `active` 及 `scope`、`client_id`、`token_type`、`exp`、`iat`、`sub`、`aud`、`iss`。

## 退出

- 浏览器访问 `/oauth2/logout?id_token_hint=<id_token>&post_logout_redirect_uri=<registered>&state=<state>` 时，Core 结束当前 issuer 会话、撤销该会话的授权与 refresh token，并在登记地址匹配时回跳。
- 没有有效 `id_token_hint` 时只显示本地退出确认，不自动回跳；本地确认表单携带会话 CSRF 令牌。
- 为登记了 `backchannel_logout_uri` 的客户端生成签名 `logout_token`（`iss`、`aud`、`iat`、`exp`、`jti`、`events`、`sid`、`sub`），通过 `POST` 表单字段 `logout_token` 发送。发送失败进入持久任务重试，间隔从 5 秒起指数增长，最长 1 小时；首次失败和最终送达写入审计；本地撤销不会因发送失败恢复。
- 不支持 Front-Channel iframe Logout。未接入撤销或 Back-Channel Logout 的依赖方本地会话不会立即失效；依赖方应自行缩短会话并消费 Token 撤销/短时 access token。

## 常见错误

| 场景 | 响应 |
| --- | --- |
| 未登录或 `prompt=none` 缺少会话 | `login_required` |
| 缺少同意或 `prompt=none` 缺少同意 | `consent_required` |
| `select_account` | `account_selection_required` |
| `request_uri` | `request_uri_not_supported` |
| PKCE 缺失/方法错误/验证失败、授权码重放、refresh 复用 | `invalid_grant` 或 `invalid_request` |
| 未登记 Redirect URI | 本地 `400 invalid_request`，不跳转 |
| 无效/过期/撤销 Token | `401 invalid_token` |
| 请求过于频繁 | `429 rate_limited` |

Token、授权码、会话和 UserInfo 响应使用 `Cache-Control: no-store`；Discovery 与 JWKS 使用公开缓存，缓存时间与签名密钥轮换窗口一致。错误响应不包含 Token、秘密或内部实现信息。
