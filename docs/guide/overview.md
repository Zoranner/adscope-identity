# 产品概览

Adscope 为多城市、相互独立的 Windows Server AD 域提供统一的人员目录、凭据管理和 OIDC 登录。Core 是唯一中心服务，保存全部权威状态，并在进程内提供身份与目录、浏览器会话和标准 OIDC 能力；Syncer 将目录状态同步到各 AD 域。

## 组件

| 组件 | 主要职责 |
| --- | --- |
| Core | 身份与目录、不可变 `person_id`、密码、用户状态、安全版本、角色、WebAuthn、OU、组、域、Syncer 访问密钥；按 issuer 隔离的浏览器会话、登录限流与锁定、CSRF；Discovery、JWKS、应用与客户端、同意、授权码、Token、refresh token、UserInfo、撤销、introspection、退出、签名密钥；统一审计与维护任务 |
| Portal | 各城市公开 HTTPS 入口、静态页面、登录/同意/管理页面、请求转发与同源校验 |
| Syncer | 从 Core 拉取目录与凭据，写入对应 AD 域 |

Core 使用一个 PostgreSQL 数据库和一个根密钥，不托管浏览器页面。应用权限仍由各应用管理，OIDC 只提供经明确映射的身份声明与授权同意。

## 入口与 Issuer

- 每个城市的 Portal 公开 HTTPS origin 是一个稳定 issuer，例如 `https://auth-a.example.com`。
- 同一个 origin 的多个 Portal 副本共用一个 issuer；新增公开入口时部署新 Portal 并登记新 issuer。
- 公共 Core 地址不是 issuer，也不提供登录入口；没有有效工作负载凭据时，Core 的协议路径返回 `404`。
- 不同 issuer 的会话、客户端、同意、授权码、refresh token、签名密钥和撤销状态相互隔离，不做跨 issuer 单点登录。
- 浏览器只访问本城 Portal；Portal 服务器把协议和管理请求统一转发到 Core，并注入本 issuer 的工作负载凭据。

## 登录与授权流程

1. 用户在 Portal 登录页输入用户名和密码，请求转发到 Core；Core 验证凭据并创建服务端会话。
2. Core 在 issuer 域设置不透明 `adscope_session` Cookie；响应体不返回会话令牌。
3. 依赖方发起 Authorization Code + PKCE S256 授权请求。Core 按 issuer 校验会话；用户同意后签发授权码。
4. 依赖方兑换授权码获得 ID Token、access token 和（满足条件时）refresh token。
5. 依赖方通过 Discovery、JWKS 和 UserInfo 验证身份并读取声明；需要即时撤销判断的资源服务使用 introspection。
6. RP-Initiated Logout 在同一数据库事务中撤销当前 issuer 会话、关联授权与 Token，并生成 Back-Channel Logout 持久任务；用户停用、删除、改密或移除 WebAuthn 凭据会递增安全版本并使旧会话和授权失效。

## 人员标识与声明

`person_id` 是人员唯一、不可变标识，同时作为 OIDC `sub`、管理接口主键、组成员引用、AD 同步匹配标识和审计目标。用户名、显示名、邮箱、联系电话和组都是人员属性，不改变 `person_id`。删除人员保留 `person_id` 占用，用户名可以重新绑定到新的 `person_id`。

标准 scope 为 `openid`、`profile`、`email`、`groups` 和 `offline_access`。客户端必须登记允许的组标识后，`groups` scope 才会输出对应组；系统不签发全局角色声明。

## 文档

- [运行部署](deployment.md)
- [安全要求](security.md)
- [系统架构](../reference/system-architecture.md)
- [OIDC 统一登录接入](../reference/oidc-integration.md)
