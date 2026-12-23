# 运行部署

## 部署关系

- 三个城市各部署一个面向本城办公电脑的 Portal，公开地址分别为 `https://auth-a.example.com`、`https://auth-b.example.com`、`https://auth-c.example.com`。每个公开 origin 是对应 issuer。
- Core 是唯一中心服务，部署在一台公网服务器上，内部提供身份与目录、浏览器会话、OIDC 协议、管理接口和同步接口；Core 自己的地址不登记为 issuer，不提供登录页面，协议路径只接受携带有效工作负载凭据的请求。
- Core 使用一个 PostgreSQL 16 数据库和一个根密钥文件；根密钥以只读卷挂载给 Core，不写入环境变量。
- Portal 服务器需要能访问 Core 的 `CENTER_URL`；受限办公电脑只需访问本城 Portal 和本城应用。
- Syncer 按 AD 域部署，通过 `CORE_URL` 访问 Core 的 `/api/syncer/*` 同步接口。

部署模板：`deploy/core`、`deploy/portal`、`deploy/syncer`。
发布工作流按同一版本构建 Core 镜像、Portal 镜像和 Syncer MSI；部署模板中的镜像 tag 与包版本一致。

## 服务配置

### Core

| 变量 | 说明 |
| --- | --- |
| `DATABASE_URL` | 唯一的 PostgreSQL 数据库连接串，必须使用 `postgres://` 或 `postgresql://` |
| `PASSWORD_ENCRYPTION_KEY` | 密码材料加密密钥，高熵随机值 |
| `PASSWORD_HASH_PROVIDER` | 密码校验算法，生产使用 `argon2id` |
| `OIDC_ROOT_KEY_FILE` | 只读挂载的 32 字节根密钥文件（原始 32 字节或 64 位十六进制） |
| `OIDC_PREVIOUS_ROOT_KEY_FILE` | 根密钥轮换期间可选的旧根密钥路径 |
| `ADSCOPE_ISSUERS` | 逗号分隔的公开 issuer 列表 |
| `PORTAL_WORKLOAD_KEYS` | 格式 `issuer=key`，登记每个 Portal 的 issuer 访问 Core 的工作负载凭据 |
| `BOOTSTRAP_IDENTITY_ADMIN_PERSON_IDS` | 首个身份平台管理员的 `person_id`，逗号分隔；完成后可移除 |
| `ADMIN_REAUTH_WINDOW_SECONDS` | 管理操作允许的 WebAuthn 重新认证窗口，默认 900 |
| `SESSION_IDLE_TTL_SECONDS` / `SESSION_ABSOLUTE_TTL_SECONDS` | 默认 3600 / 43200 |
| `LOGIN_MAX_FAILURES` / `LOGIN_FAILURE_WINDOW_SECONDS` / `LOGIN_LOCK_SECONDS` / `LOGIN_LOCK_MAX_SECONDS` | 默认 5 次 / 900 秒 / 900 秒 / 3600 秒 |
| `OIDC_AUTH_CODE_TTL_SECONDS` / `OIDC_TOKEN_TTL_SECONDS` | 默认 120 / 300 |
| `OIDC_REFRESH_IDLE_TTL_SECONDS` / `OIDC_REFRESH_ABSOLUTE_TTL_SECONDS` | 默认 30 天 / 90 天 |
| `OIDC_AUTH_REQUEST_TTL_SECONDS` | 默认 300 |
| `OIDC_RATE_LIMIT_PER_IP_PER_MINUTE` / `OIDC_RATE_LIMIT_PER_CLIENT_PER_MINUTE` | 默认 120 / 600 |
| `BIND_ADDR` | 监听地址，默认 `127.0.0.1:8080`；容器模板设置为 `0.0.0.0:8080` |

Core 启动时必须能读取根密钥并解密每个 issuer 当前活动签名密钥；否则拒绝启动。签名私钥由 Core 生成并以 AES-256-GCM 加密后存入中心数据库，Portal 与 Syncer 不持有根密钥或签名私钥。

Core 启动时拒绝已废弃的 `SESSION_URL`、`OIDC_URL`、`CORE_URL`、`INTERNAL_SERVICE_KEY`、`CORE_WORKLOAD_KEY`、`SESSION_WORKLOAD_KEY`、`OIDC_WORKLOAD_KEY`、`MANAGEMENT_TOKEN`、`SESSION_KEY`、`OIDC_ISSUERS`、`OIDC_PRIVATE_KEY_FILE`、`PORTAL_ACCESS_KEY`、`PORTAL_ACCESS_KEYS`、`OIDC_LOOPBACK_HTTP` 及旧 `ADSS_*`/`ADSCOPE_*` 兼容变量。Portal 同样拒绝 `PORTAL_ACCESS_KEY`、`CORE_URL`、`SESSION_URL`、`OIDC_URL`、`CORE_WORKLOAD_KEY`、`SESSION_WORKLOAD_KEY`、`OIDC_WORKLOAD_KEY` 和 `INTERNAL_SERVICE_KEY`。

### Portal

| 变量 | 说明 |
| --- | --- |
| `CENTER_URL` | 唯一中心服务的 HTTPS origin |
| `WORKLOAD_KEY` | 本 issuer 访问中心服务的工作负载凭据，需与中心服务 `PORTAL_WORKLOAD_KEYS` 中本 issuer 的值一致 |
| `PUBLIC_ISSUER` | 本 Portal 的公开 HTTPS origin，同时是 issuer |
| `LISTEN_ADDR` | 默认 `0.0.0.0:18086` |
| `WEB_ROOT` | 静态资源目录；默认 `portal/static` 或 `portal/web/.output/public` |
| `LOGIN_ENABLED` / `ADMIN_ENABLED` | 是否开放登录/管理页面；公网入口关闭管理 |
| `TLS_CERT_FILE` / `TLS_KEY_FILE` | Portal 自己终止 TLS 时成对配置 |

`CENTER_URL` 必须是 HTTPS origin，且不能包含路径、查询、片段或 userinfo；`PUBLIC_ISSUER` 必须是本 Portal 的 HTTPS origin 并登记在中心服务 `ADSCOPE_ISSUERS` 中。Portal 不信任客户端 `Host` 或 `Forwarded`，由中心服务按工作负载凭据确定 issuer。Core 的监听端口只应由本机或受信内部 HTTPS 反向代理访问。

## 三个城市与工作负载凭据

三个城市的 Portal 各自配置自己的 `PUBLIC_ISSUER` 和一个 `WORKLOAD_KEY`；中心服务在 `PORTAL_WORKLOAD_KEYS` 中登记每个 issuer 与唯一 key 的对应关系：

```text
ADSCOPE_ISSUERS=https://auth-a.example.com,https://auth-b.example.com,https://auth-c.example.com
PORTAL_WORKLOAD_KEYS=https://auth-a.example.com=<key-a>,https://auth-b.example.com=<key-b>,https://auth-c.example.com=<key-c>
```

每个 key 使用 `openssl rand -hex 32` 生成，至少 32 个可打印 ASCII 字符且不能包含逗号；不同 issuer 的 key 不能重复。`PORTAL_WORKLOAD_KEYS` 必须覆盖 `ADSCOPE_ISSUERS` 中的全部 issuer。

## 签名密钥与根密钥轮换

1. 首次启动时 Core 为每个 issuer 生成独立的 RSA 2048 签名密钥并作为 active 密钥。
2. 轮换签名密钥：管理员在 Portal `/admin/keys` 页面或调用中心服务的 `POST /api/admin/oidc/keys/rotate` 创建 `pending` 密钥；新公钥立即进入 JWKS。
3. 等待至少 JWKS 缓存时间后调用 `action=activate`；旧密钥转为 `retiring` 并继续保留在 JWKS。
4. 当旧密钥签发的 Token 与 Back-Channel Logout Token 超过有效期与缓存时间后，调用 `action=retire` 从 JWKS 移除。
5. 泄露时调用 `action=revoke` 立即撤销密钥并启用新 active 密钥；旧 Token 会在自然过期前验证失败。

根密钥轮换：配置 `OIDC_PREVIOUS_ROOT_KEY_FILE` 与新的 `OIDC_ROOT_KEY_FILE` 后重启，再调用 `POST /api/admin/oidc/keys/reencrypt` 重新加密全部私钥，确认成功后移除旧根密钥文件并再次重启。

## 本地开发与验证

本地从仓库根目录启动 Core 与 Portal，环境变量参考 `deploy/core/.env.example` 和 `deploy/portal/.env.example`。PostgreSQL 数据库可通过本地实例或临时实例提供；`ADSCOPE_TEST_POSTGRES_URL` 指向一次性测试数据库后，可执行带 `--ignored` 的中心会话/OIDC 契约与存储集成测试：

```text
cargo test -p adscope-core --test session_contract -- --ignored
cargo test -p adscope-core --test oidc_contract -- --ignored
cargo test --manifest-path crates/store/Cargo.toml --test postgres_contract --test session_revocation_contract -- --ignored
```

Docker 部署使用各目录的 `docker-compose.yml` 与 `.env`：

```text
cp deploy/core/.env.example deploy/core/.env
cd deploy/core
docker compose up -d
```

Portal 同样按目录启动。前端变更后执行 `bun run --cwd portal/web typecheck` 与 `bun run --cwd portal/web build`，并将 `portal/web/.output/public` 同步到 `portal/static`。
