# 系统架构

## 服务与数据归属

| 部署单元 | 权威数据 | 不承担 |
| --- | --- | --- |
| Core | 全部权威状态：人员与 `person_id`、凭据、安全版本、管理员角色、WebAuthn、OU、组、域、Syncer 密钥、会话与登录限流、issuer、应用与客户端、同意、授权请求与授权码、授权与 Token、签名密钥、Back-Channel 任务、统一审计 | 浏览器页面托管 |
| Portal | 静态页面、入口开关、请求转发与同源校验 | 私钥、客户端秘密、独立身份数据、服务端会话状态 |
| Syncer | 本地同步状态 | 用户登录与 OIDC |

Core 是唯一中心服务，内部按身份与目录、会话、OIDC、接口和维护任务组织。只有一个 PostgreSQL 数据库、一个 schema 初始化入口和一个根密钥文件；模块间通过进程内调用共享数据库事务，不存在独立 Session/OIDC 服务、内部 HTTP 接口或跨进程 outbox。

## 入口与网络

```text
办公电脑 -> 本城 Portal (https://auth-a.example.com)
               |-- /api/*, /oauth2/*, /.well-known/*  -> Core（CENTER_URL）
Portal 服务器 -> Core（单个 HTTPS 上游 + 本 issuer 的 WORKLOAD_KEY）
Core -> PostgreSQL（唯一权威状态）
Core -> 根密钥文件（只读挂载）
Syncer -> Core /api/syncer/*（域级 syncer key）
Syncer -> AD 域控（LDAP 389 + Kerberos）
```

- Portal 只监听受信网络端口；公开入口由前置 HTTPS 或 Portal 自身 TLS 提供。Portal 把 `/api/*`、`/oauth2/*`、`/.well-known/*` 统一转发到 `CENTER_URL`，其他路径返回静态页面。
- Core 部署在公网服务器，不托管登录页面；没有有效工作负载凭据时，协议路径返回 `404`。Core 只按请求头 `x-adscope-workload-key` 反查 issuer，不使用 `Host`、`Forwarded`、`X-Forwarded-Host` 或查询参数。
- 每个 Portal 的公开 HTTPS origin 是稳定 issuer，并只持有一个本 issuer 的 `WORKLOAD_KEY`。
- Portal 丢弃客户端自带的 `Host`、`x-adscope-workload-key`、`x-adscope-session-token`、`x-adscope-client-ip`、`x-adscope-internal-key` 及 hop-by-hop 头，再注入本 Portal 的凭据、从 `adscope_session` Cookie 提取的会话令牌和连接来源地址。

## 主要流程

### 登录

1. Portal 将 `/api/auth/login` 转发到 Core，并注入本 issuer 的 `x-adscope-workload-key`。
2. Core 会话模块按 issuer 和用户名/IP 检查登录限流，调用同进程的身份模块校验密码与用户状态。
3. Core 创建服务端会话，保存令牌摘要，设置 `adscope_session` Cookie，返回会话元数据与 CSRF 令牌（不返回会话令牌）。

### 授权

1. Core 的 OIDC 模块校验授权请求、客户端状态、精确 Redirect URI、PKCE S256 和 scope。
2. Portal 转发浏览器会话令牌作为 `x-adscope-session-token`；Core 在同进程内校验会话并取得会话上下文。
3. 需要登录或重新认证时重定向到 `/login`；需要同意时创建授权请求并重定向到 `/authorize?request_id=...`。
4. 确认页读取 `/api/oauth2/authorize/context`，提交 `request_id`、`csrf_token` 和 `decision`。同意记录绑定 issuer、客户端、人员和 scope。
5. 批准后签发一次性授权码并跳转回登记的 Redirect URI。

### Token 与用户信息

- 授权码兑换在一个数据库事务中消费授权码、创建授权、保存 access/refresh token 并写审计。
- 刷新在单个事务中轮换 refresh token 并写入新 access token；旧 refresh 复用会撤销整个授权。
- UserInfo 和 introspection 每次都校验客户端状态、授权、会话、人员状态与安全版本。
- introspection 只允许登记为 `can_introspect` 的 confidential client，并且只能查询 audience 属于该调用方的 Token。

### 退出与撤销

- RP-Initiated Logout 结束当前 issuer 会话，撤销该会话关联的授权和 refresh token，并为登记了 Back-Channel Logout URI 的客户端生成持久任务。
- 会话撤销、关联授权与 access/refresh token 撤销、Back-Channel Logout 任务写入和审计在同一数据库事务内完成；不再有会话到 OIDC 的跨服务 outbox。
- 人员安全版本变化时，Core 撤销该人员全部 issuer 的会话、授权与 refresh token；后台维护循环每 5 秒发送待处理的 Back-Channel Logout 任务并重试失败任务。

## 不变量

- 已登记的 issuer origin 不随部署、副本或内部地址改变。
- 不同 issuer 的客户端、授权码、Token、refresh token、会话、签名密钥互不混用。
- `person_id` 与已签发 `sub` 不修改、不复用；OIDC 身份按 `(iss, sub)` 区分。
- 同一 issuer 只有一个 active 签名密钥；新公钥先经 JWKS 发布，旧公钥在相关 Token 过期前保留。
- Core 在数据库、根密钥或活动签名密钥不可用时拒绝启动或失败关闭，不在 Portal 本地签发 Token、绕过同意或接受未登记 issuer。
- 短时 JWT 在自然过期前可能通过资源服务本地校验；即时撤销通过 UserInfo、refresh、introspection 和短过期时间体现。
