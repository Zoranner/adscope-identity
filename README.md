# Adscope

Adscope 统一管理多个独立 Windows Server AD 域中的组织结构、用户、组和密码，并由各域 Syncer 从 Core 同步到本地域控。同步方向为 Core 到 AD 域，域内人工修改不会回写。

## 服务组成

- **Core**：唯一中心服务，内部按身份与目录、浏览器会话、OIDC 协议、HTTP 接口和维护任务组织；保存人员、凭据、安全版本、角色、WebAuthn、会话、授权、Token、签名密钥与统一审计，使用一个 PostgreSQL 数据库和一个根密钥。Core 不托管登录页面，只提供受工作负载凭据保护的接口。
- **Portal**：每个城市一个公开入口，托管静态页面，并把 `/api/*`、`/oauth2/*`、`/.well-known/*` 统一转发到 Core；不保存数据库连接、签名私钥、客户端秘密或服务端会话状态。
- **Syncer**：将 Core 的目录与凭据状态同步到对应 AD 域，不在 OIDC 登录链路上。

## 身份与入口

普通用户入口为 `/login`，管理入口为 `/admin`。每个可访问的 Portal 公开 HTTPS origin 是一个独立 issuer；同一 origin 的多个 Portal 副本复用同一个 issuer。三个城市的 Portal 各自部署，不同 origin 之间不共享 Cookie，也不做跨 issuer 单点登录。

公共 Core 地址不是 issuer；没有有效工作负载凭据时，Core 的协议路径返回 `404`。Core 只按 Portal 注入的工作负载凭据确定 issuer，不信任 `Host`、`Forwarded` 或查询参数中的 issuer。

## 部署

部署模板只有 Core、Portal、Syncer 三个单元；Core 与 PostgreSQL、根密钥文件一起部署，Portal 只连接一个 `CENTER_URL`。部署模板位于：

- `deploy/core`
- `deploy/portal`
- `deploy/syncer`

Core 与 Portal 的地址、工作负载凭据、根密钥和存储要求见[运行部署](docs/guide/deployment.md)。安全边界见[安全要求](docs/guide/security.md)。

Syncer 以原生 Windows 服务运行在 AD 域内，使用对应域生成的访问密钥访问 Core，并以 `NetworkService` 计算机账号通过 Kerberos GSS-API 写入 AD；真实模式只接受 `ldap://<FQDN>:389`。

## 文档

- [产品概览](docs/guide/overview.md)
- [运行部署](docs/guide/deployment.md)
- [安全要求](docs/guide/security.md)
- [系统架构](docs/reference/system-architecture.md)
- [OIDC 统一登录接入](docs/reference/oidc-integration.md)
- [技术参考](docs/reference/README.md)
