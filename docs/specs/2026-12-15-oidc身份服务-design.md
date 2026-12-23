# Adscope 整体设计

## 结论

Adscope 是面向多个相互独立 Windows Server AD 域的统一身份与目录平台，由三个部署单元构成：

- **Core（中心服务）**：唯一中心进程，内部包含身份与目录、浏览器会话、OIDC 协议、管理接口和目录同步接口；使用一个 PostgreSQL 数据库和一个根密钥。
- **Portal（城市入口）**：每个城市一个，提供本城唯一的浏览器入口、静态页面、同源校验和向中心服务的转发；不保存业务状态、数据库连接或私钥。
- **Syncer（目录同步器）**：每个 AD 域一个 Windows 服务，使用本域密钥从中心拉取期望状态并单向写入本域 AD。

三个城市 Portal 各自的公开 HTTPS origin 是一个稳定 issuer。中心服务的公网地址不是 issuer，也不提供登录页面；只提供受工作负载凭据保护的 API。管理员入口位于本城 Portal 的 `/admin`，安全由有效会话、管理员角色、WebAuthn 重新认证和 CSRF 校验保证。

OIDC/OAuth 协议在仓库内实现，不引入外部 IdP、协议产品、托管身份服务或外部密钥服务。三个 issuer 各自拥有独立的客户端、授权事务、同意、会话、Token、签名密钥和 JWKS。系统没有生产数据，目标 schema、接口和配置直接替换现有五服务实现，不保留兼容层。

## 依据

- 运行环境是一台公网中心服务器和三个城市办公内网。三个城市的 Portal 服务器可访问中心，办公终端只能访问本城 Portal 和本城应用；每个城市公开 HTTPS origin 是一个稳定 issuer。
- 系统尚未投入生产，没有需要保留的人员、凭据、会话、客户端、授权或密钥数据；开发数据库按目标 schema 直接重建。
- 需求要求完整 OIDC 能力：Discovery、JWKS、Authorization Code + PKCE S256、Token、UserInfo GET/POST、refresh token 轮换与复用检测、Token 撤销、introspection、RP-Initiated Logout、Back-Channel Logout 和签名密钥轮换。
- 需求要求管理员角色隔离、WebAuthn 重新认证、安全版本撤销、登录限流与锁定、统一审计和故障关闭。
- 人员模型使用不可变 `person_id`，不保留独立工号；`employee_id` 不进入设计、schema、接口或部署配置。
- 单中心部署、无生产数据、无多副本或跨城扩容需求。

## 边界

- 本文确定系统结构、部署单元、模块职责、对象归属、关键行为、不变量和验证方式；不规定内部 Rust 函数和界面样式。
- OIDC/OAuth 协议在仓库内实现，不采用外部 IdP、协议产品或托管身份服务。
- 不建设业务 RBAC 平台，不输出全局角色声明；应用权限由各应用管理。
- 不实现动态客户端注册、Device Authorization Grant、隐式流程、密码授权、SAML、OIDC 联邦、PAR、JAR、Front-Channel iframe Logout 或跨 issuer 单点登录。
- 不引入 VPN、复杂网络分区、多副本、多活、跨城数据复制或高可用设施；不以网络位置或网络隔离作为授权依据。
- 无生产数据，schema、接口和配置直接替换现有实现，不保留旧 schema、旧 API、旧环境变量、旧会话、旧授权码、旧密钥路径或兼容 Token。
- 依赖方未接入退出或撤销机制时，其本地会话不会因本端撤销立即失效；本设计保证协议通知、撤销状态和短时 Token 过期。

## 目标与非目标

### 目标

- 三个部署单元：Core、Portal、Syncer；Core 内按身份与目录、会话、OIDC、接口、维护模块组织；一个 PostgreSQL 数据库和一个根密钥。
- 三个城市 Portal 各自是稳定 issuer；办公终端无法访问公网时仍能在本城完成登录、授权、Token 交换、UserInfo、撤销和退出。
- 提供完整协议能力：Discovery、JWKS、Authorization Code + PKCE S256、Token、UserInfo GET/POST、refresh token 轮换与复用检测、Token 撤销、introspection、RP-Initiated Logout、Back-Channel Logout、密钥发布与轮换。
- 管理员角色隔离、WebAuthn 重新认证、登录限流与锁定、会话与授权撤销、统一审计和故障关闭。
- 同一人员的 `person_id` 与 `sub` 跨 issuer 稳定；客户端、授权、会话、同意与 Token 按 issuer 隔离。
- PostgreSQL 持久化全部权威状态，支持单实例重启恢复。
- 工程源码与测试文件不超过 450 行，按领域和职责拆分目录。

### 非目标

- 不把三个城市合并成一个 issuer，不共享跨域 Cookie，不做跨 issuer 单点登录。
- 中心公网地址不提供登录页面、Discovery、JWKS 或 issuer 身份。
- 不实现业务权限模型、全局角色声明、社交登录、SAML、OIDC 联邦或外部 IdP 接入。
- 不实现动态客户端注册、Device Authorization Grant、隐式流程、密码授权、PAR、JAR、Front-Channel iframe Logout。
- 不提供多副本、高可用、多活或跨城复制；不迁移已有生产数据。

## 事实与约束

- 每个城市各有一个可由本城浏览器访问的 HTTPS origin；同一 origin 稳定对应同一 issuer，不随部署或实例变化。issuer 只包含 HTTPS scheme、host 和可选端口，不含 userinfo、路径、查询参数或片段；Host 统一小写并去掉末尾点，默认 443 端口省略。
- Portal 服务器可访问公网中心；受限办公终端只能访问本城 Portal 和本城应用。Portal 是中心与浏览器之间的入口组件，也是系统信任组件。
- 所有域共用一套人员与凭据事实；人员在不同 issuer 登录时使用相同 `person_id`，OIDC 身份按 `(iss, sub)` 区分。
- 中心服务位于公网，不存在由网络位置定义的“受信内侧”。每个进入 issuer 命名空间的请求必须由工作负载凭据确定 issuer；管理操作由会话、角色、WebAuthn 重新认证和 CSRF 判定。
- 中心使用一个 PostgreSQL 数据库和一个根密钥文件；运行态不依赖 SQLite、进程内会话、进程内授权码或进程内签名密钥。
- 每个 Portal 只持有一个本 issuer 的工作负载凭据；凭据只证明 Portal 与该 issuer 的入口关系，不代表管理员权限。
- Portal 和中心都不使用 `Host`、`Forwarded` 或查询参数推导 issuer；中心忽略这类输入。
- 单中心进程为设计规模；不以多副本共享、跨进程缓存或进程内锁作为一致性基础。

## 设计原则

- **一个中心权威，三个城市入口。** 人员、凭据、会话、授权、密钥和审计只由中心服务维护；Portal 和 Syncer 不持有权威状态。
- **模块化，不做服务化。** 身份与目录、会话、OIDC 是中心服务内的职责模块，在同一进程内直接调用；部署单元只有 Core、Portal、Syncer。
- **信任来自显式凭据和状态，不来自网络位置。** 每个进入 issuer 命名空间的请求必须由工作负载凭据确定 issuer；管理操作必须校验会话、角色、重新认证和 CSRF。
- **失败关闭。** 数据库、根密钥、签名密钥或必需状态不可用时拒绝请求，不降级签发、不生成临时密钥、不回退到默认 issuer。
- **统一撤销轴。** `security_version`、会话撤销、授权与 Token 撤销在同一权威状态中传播；审计与状态变更同事务提交。
- **最小运维。** 一个中心服务、一个数据库、一个根密钥；不为假想扩容引入多副本、多数据库或跨进程协调。
- **工程边界与职责一致。** 源码按领域拆目录，单个工程源码与测试文件不超过 450 行。

## 方案与取舍

### 总体架构

```text
城市办公终端 ──HTTPS──> 本城 Portal（issuer A / B / C）
                              │
                              │ HTTPS + 本 issuer 的 workload key
                              ▼
                        公网中心服务器
                        Core 中心服务（单进程）
        身份与目录 | 浏览器会话 | OIDC | 管理 API | 同步 API
                              │
                              ├── PostgreSQL（唯一权威状态）
                              └── 根密钥文件（只读挂载）

AD 域 ──LDAP/Kerberos──> 域内 Syncer ──HTTPS + 本域 syncer key──> 中心服务同步 API
```

### 部署单元

| 单元 | 承担 | 不承担 |
| --- | --- | --- |
| Portal | 本城公开入口、登录/同意/管理页面、静态资源、同源校验、请求转发、注入本 issuer 的工作负载凭据 | 业务数据、数据库连接、会话存储、私钥、客户端秘密、OIDC 协议判断 |
| Core | 人员、凭据、安全版本、管理员角色、WebAuthn、OU、组、域、浏览器会话、OIDC 协议、管理 API、目录同步 API、审计 | 浏览器页面托管、按网络位置授予权限 |
| Syncer | 从中心拉取本域目录和凭据期望状态，单向写入本域 AD | 用户登录、OIDC 协议、其他域同步 |

采用单中心服务而不是把身份、会话、OIDC 拆成三个部署单元：运行环境只有一台公网服务器，进程或网络隔离无法抵抗同机 root 权限；拆分为多个服务只会增加内部 HTTP、内部密钥、独立数据库和跨服务一致性负担。在单个进程内保留三个职责明确的模块和目录边界，可以保持职责清晰，并让会话撤销、授权撤销与审计走同一个数据库事务。代价是同机失陷会同时影响身份、会话和签名私钥，详见「安全边界与失败模式」。

### 中心服务内部模块

| 模块 | 职责 |
| --- | --- |
| 身份与目录 | 人员与 `person_id`、密码凭据、用户状态、`security_version`、管理员角色、WebAuthn 凭据、OU、组、域、Syncer 密钥、凭据校验、人员当前状态查询 |
| 会话 | 按 issuer 隔离的服务端浏览器会话、登录与重新认证、登录限流与锁定、CSRF、会话撤销、会话审计 |
| OIDC | issuer 命名空间、应用与 issuer 客户端、秘密摘要、同意、授权请求、授权码、授权、access/refresh token、UserInfo、撤销、introspection、退出、Back-Channel Logout、签名密钥与 JWKS、协议审计 |
| 接口 | 对外 HTTP API（`/api/*`、`/oauth2/*`、`/.well-known/*`、`/api/syncer/*`）以及认证、授权适配 |
| 维护 | 过期数据清理、Back-Channel Logout 任务重试等后台任务 |

模块之间通过进程内调用共享状态和数据库事务，不设内部 HTTP 接口、内部服务密钥或跨进程 outbox。会话撤销与关联授权、refresh token 的撤销在同一事务内完成；对外 Back-Channel Logout 通知仍使用持久任务重试。维护任务可重复执行，不改变未过期或未送达状态。

### 入口、Issuer 与工作负载

- 每个城市 Portal 的公开 HTTPS origin 是一个稳定 issuer；同一 origin 始终对应同一个 issuer，部署或实例变化不改变 issuer。新增登录入口需要新增 Portal 并登记新的 issuer。
- 每个 issuer 的 Discovery、JWKS、authorize、token、userinfo、revoke、introspect 和 logout 端点都位于该 issuer origin 下，由本城 Portal 转发到中心服务。返回的 issuer 与端点 URL 使用 Portal 登记的公开 issuer，不使用中心地址或内部地址。
- 中心服务的公网地址不是 issuer；没有有效工作负载凭据时，不提供登录页面、Discovery、JWKS 或 OIDC 端点，直接访问协议路径被拒绝或返回 404。
- 中心服务只根据工作负载凭据确定 issuer；不信任 `Host`、`Forwarded`、`X-Forwarded-Host` 或查询参数中的 issuer。凭据无效、缺失、重复或未知时拒绝进入任何 issuer 命名空间。
- 每个 Portal 只持有本 issuer 访问中心服务的一个工作负载凭据。工作负载凭据只证明 Portal 与该 issuer 的入口关系，不代表管理员权限。
- 同一 issuer 的会话、客户端、同意、授权码、Token、签名密钥和 JWKS 相互隔离；不跨 issuer 共享或单点登录。
- Portal 丢弃客户端提供的服务间身份或来源地址请求头，只注入本 Portal 的凭据和连接来源信息。

### 人员、客户端与声明

中心服务为每个人员生成不可变 `person_id`。它是人员唯一标识、管理接口主键、组成员引用、AD 同步匹配标识和 OIDC `sub`。删除人员保留 `person_id` 的占用事实，`person_id` 不得重新分配；用户名可以重新绑定到新的 `person_id`。用户名、邮箱、显示名、组和所属域都是人员属性，修改这些属性不改变 `person_id` 和 `sub`。

客户端登记分为两级：

- 应用：一个稳定的 `application_id` 和应用名称，对应一个依赖方。
- issuer 客户端：一个应用在一个 issuer 下的独立注册，包含该 issuer 内的 `client_id`、客户端类型、允许的 scope、认证方式、Redirect URI、退出回跳地址、Back-Channel Logout 地址、是否允许 refresh、会话限制和信任级别。

一个应用可以分别在三个 issuer 登记客户端，但每个 issuer 客户端拥有独立秘密、回调地址和授权状态。禁止一个客户端的秘密、授权码、refresh token 或 access token 在另一个 issuer 使用。Redirect URI 和退出回跳地址按登记值精确匹配，不接受通配符。普通客户端使用 HTTPS；仅有明确登记的桌面公共客户端可以使用环回 `http://127.0.0.1` 或 `http://[::1]` 地址。

可申请的标准 scope 为 `openid`、`profile`、`email`、`groups` 和 `offline_access`。组声明只在客户端登记了明确映射且获得对应授权时输出稳定组标识；AD 安全组不会自动等同于应用权限，系统不签发全局角色声明。

ID Token 的 `aud` 固定为客户端 `client_id`。access token 以本次授权登记的资源为 `aud`；只访问 UserInfo 时，`aud` 指向本 issuer 的 UserInfo 资源。任何 access token 都不跨应用或跨 issuer 共用。

### 浏览器会话与重新认证

Portal 在 issuer 域设置名为 `adscope_session` 的 Cookie，值是不透明随机会话令牌。Cookie 使用 `Secure`、`HttpOnly`、`SameSite=Lax`、`Path=/`，不设置跨主机 `Domain` 属性。会话令牌不出现在 JSON 响应体、页面存储、URL、日志或审计中。

会话模块只保存会话令牌的不可逆摘要，并保存独立的公开 `sid`、`issuer`、`person_id`、认证时间 `auth_time`、认证方式 `amr`、认证等级 `acr`、安全版本、创建时间、最近使用时间、空闲过期时间、绝对过期时间和撤销时间。默认空闲期限为 1 小时，绝对期限为 12 小时；issuer 策略可以缩短，重新认证不能延长绝对期限。

身份与目录模块为每个人员维护只增不减的 `security_version`。停用用户、删除用户、修改或重置密码、移除 WebAuthn 凭据以及管理员显式撤销全部会话时，在同一事务递增安全版本。会话校验、授权码签发、refresh token 兑换、UserInfo 和 introspection 都读取当前状态与安全版本；人员停用、删除或版本不一致时，会话和授权立即失效。重新启用用户不会恢复旧会话。

普通登录使用密码，认证等级为 `pwd`。用户和管理员可以登记 WebAuthn 凭据；使用 WebAuthn 重新认证后认证等级为 `webauthn`，`amr` 记录实际使用的方式。客户端可以通过 `acr_values=webauthn` 要求 WebAuthn，也可以通过 `max_age` 强制重新认证。一次 WebAuthn 认证只提升当前 issuer 的当前会话，不改变其他 issuer 或其他会话的认证等级。

管理接口要求当前 issuer 的有效会话、管理员角色，以及最近 15 分钟内完成的 WebAuthn 重新认证；所有改变状态的管理写操作还要求会话绑定的 CSRF 令牌。管理页面位于本城 Portal `/admin`，其是否开放由部署的功能开关决定，不作为安全边界。即使直接从其他路径调用中心管理接口，也执行同样的会话、角色、WebAuthn 重新认证和 CSRF 校验。

会话撤销和退出按 issuer 执行。RP-Initiated Logout 结束当前 issuer 会话，撤销由该会话签发的授权码、授权和 refresh token，并为该会话下已登记的客户端生成 Back-Channel Logout 任务；其他 issuer 的会话不受影响。管理员执行“撤销该人员全部会话”或安全版本变化时，撤销该人员全部 issuer 的会话、授权和 refresh token。

Portal 对会改变状态的浏览器请求校验同源 `Origin`；中心服务校验绑定当前会话的 CSRF 令牌。CSRF 令牌在登录或重新认证后轮换，不跨会话复用。登录失败默认在 15 分钟内 5 次后锁定 15 分钟，重复失败延长至最长 1 小时，管理员可以解锁；账号不存在、停用和密码错误使用相同响应。

### OIDC 与 OAuth 协议

每个 issuer 提供以下协议路径，由本城 Portal 转发到中心服务的 OIDC 模块：

| 路径 | 行为 |
| --- | --- |
| `/.well-known/openid-configuration` | 返回本 issuer 的 Discovery 元数据 |
| `/.well-known/jwks.json` | 返回本 issuer 当前可用于验证签名的公钥集合 |
| `/oauth2/authorize` | 处理授权请求、登录跳转和同意确认 |
| `/oauth2/token` | 兑换授权码和 refresh token |
| `/oauth2/userinfo` | 返回当前 access token 对应的人员声明，支持 GET 和 POST |
| `/oauth2/revoke` | 执行 RFC 7009 Token 撤销 |
| `/oauth2/introspect` | 执行 RFC 7662 Token introspection |
| `/oauth2/logout` | 执行 RP-Initiated Logout |

协议行为固定如下：

- 只接受 Authorization Code 流程，`response_type=code`，`response_mode=query`。隐式流程、混合流程、密码授权和 Device Authorization Grant 返回 `unsupported_response_type` 或 `unsupported_grant_type`。
- 所有授权请求必须使用 PKCE，且只接受 `S256`。缺少 `code_challenge`、使用 `plain` 或校验失败时拒绝授权码兑换。
- 支持 `prompt=none|login|consent`：`none` 在缺少有效会话或同意时分别返回 `login_required` 或 `consent_required`，不展示页面；`login` 强制重新认证；`consent` 强制确认。`select_account` 返回 `account_selection_required`。不接受 `request`、`request_uri` 和 `claims` 参数，`request_uri` 返回 `request_uri_not_supported`，其余返回 `invalid_request`。
- confidential client 支持 `client_secret_basic` 和 `client_secret_post`；public client 使用 `none` 并依赖 PKCE。一次请求出现多个或冲突的客户端认证凭据时拒绝。客户端秘密不得放入查询参数。
- 授权请求的 `redirect_uri` 必须与客户端登记值精确匹配。Redirect URI 非法时在 Portal 本地显示错误，不跳转到未登记地址。`state` 原样返回；提交的 `nonce` 写入 ID Token。
- 授权码最长有效 120 秒，只能兑换一次，兑换和失效在一个数据库事务内完成。重复兑换授权码时撤销由该授权码签发的 Token 并记录安全审计。
- ID Token 使用 RS256，包含 `iss`、`sub`、`aud`、`exp`、`iat`、`auth_time`、`nonce`、`acr`、`amr` 和 `sid`。`sub` 为 `person_id`，`aud` 为客户端 `client_id`。ID Token 只表达登录身份，不作为业务 API 凭据。
- access token 使用 RS256，包含 `iss`、`sub`、`aud`、`exp`、`iat`、`client_id`、`scope`、`jti` 和 `sid`。默认有效期为 300 秒；ID Token 和 access token 的期限只能按 issuer 策略缩短。
- refresh token 使用高熵不透明随机值，服务端只保存摘要。只有客户端登记允许 refresh 且授权请求包含 `offline_access` 时才签发。每次刷新轮换 refresh token；已使用 refresh token 再次出现时，撤销整个授权及其派生授权并记录审计。refresh token 空闲期限为 30 天、绝对期限为 90 天，可按 issuer 或客户端策略缩短。
- 刷新、UserInfo 和 introspection 每次都校验客户端状态、授权状态、人员当前状态、安全版本和会话撤销状态，任一校验失败即失败关闭。
- UserInfo 同时支持 GET 和 POST，使用 `Authorization: Bearer` 传递 access token，根据 `openid`、`profile`、`email` 和已登记的组映射返回声明。UserInfo 读取当前人员属性，不返回已删除或已停用人员。
- `/oauth2/revoke` 撤销 refresh token 时同时撤销对应授权，并记录 access token 的 `jti` 撤销状态；撤销 access token 时使其在 UserInfo 和 introspection 中失效，依赖本地 JWT 校验的资源服务只能等待其自然过期。未知或不属于当前客户端的 Token 按 RFC 7009 返回 `200`，不泄露存在性。
- `/oauth2/introspect` 只接受登记为资源服务或 introspection 调用方的 confidential client。调用方只能查询面向自己的 audience 的 Token；未授权调用返回 `401`。响应中的 `active` 依据过期、撤销、客户端、授权和人员当前状态计算。
- `/oauth2/logout` 接受 `id_token_hint`、`client_id`、`post_logout_redirect_uri` 和 `state`。自动回跳需要有效的 `id_token_hint`，并且 `post_logout_redirect_uri` 与客户端登记值精确匹配；缺少有效提示时只显示本地退出确认。退出结束当前 issuer 会话，撤销该会话关联的授权和 refresh token，并向登记的 Back-Channel Logout 地址发送签名登出通知。
- Back-Channel Logout 通知使用独立签名 Token，包含 `iss`、`aud`、`iat`、`jti`、`events` 和会话 `sid`。发送失败进入持久任务重试，间隔从 5 秒起指数增长，最长 1 小时；重试期间本地会话和授权保持撤销状态。首次失败和最终送达写入审计，后续重试只更新尝试次数、下次尝试时间和最后错误，不重复写失败审计。
- 所有 Token、授权码、会话和 UserInfo 响应使用 `Cache-Control: no-store`。日志、审计、错误响应和页面存储不得包含密码、客户端秘密、授权码、Token、Cookie 或签名私钥。

不支持 Front-Channel iframe Logout。依赖方需要即时退出时接入 Back-Channel Logout 或 Token 撤销。

### 客户端管理、同意与信任

管理员在中心服务的 OIDC 管理接口登记和管理应用与 issuer 客户端，入口位于本城 Portal `/admin`。客户端秘密只在下发时显示一次，数据库只保存密码学摘要。客户端支持当前秘密和下一个秘密并行有效，管理员可以提前签发下一个秘密，依赖方切换完成后停用旧秘密；秘密不得写入日志、审计、查询参数或普通配置文件。

除管理员明确批准的内部受信客户端外，首次授权和 scope 扩大都要显示确认页。同意记录绑定 issuer、客户端、人员和 scope 版本；受信决定同样绑定 issuer、客户端、scope 和信任版本。客户端 scope 扩大、信任版本变化或用户撤销同意时，旧 authorization grant 和 refresh token 一并撤销并要求重新确认。

停用客户端立即拒绝新的授权请求和 refresh 请求，并撤销该客户端的授权和 refresh token。已经签发的短时 access token 在过期前仍可能被本地校验通过，资源服务接入 introspection 时立即得到失败结果。

### 签名密钥与密钥管理

每个 issuer 拥有独立 RSA 签名密钥，算法为 RS256，私钥至少 2048 位，每个密钥有唯一 `kid`。私钥由中心服务的 OIDC 模块生成，使用 AES-256-GCM 和每条记录独立的随机 nonce 加密后保存到中心数据库。根密钥从受限权限的文件加载，以只读方式挂载给中心服务；中心服务以外的组件、Portal、Syncer 和浏览器不读取根密钥或私钥。

中心服务启动时必须能加载根密钥并解密当前活动签名密钥。根密钥缺失、不可读或活动签名密钥无法解密时，中心服务拒绝启动，不生成进程内临时密钥，也不降级到其他 issuer 或其他密钥。

根密钥支持新旧两个版本重叠：新根密钥加入后只用于新写入，旧根密钥继续解密现有密钥；中心服务在事务中把全部加密私钥重新加密后移除旧根密钥，并记录审计。

密钥状态为 `pending`、`active`、`retiring`、`retired` 和 `revoked`。每个 issuer 同时只有一个 `active` 签名密钥。JWKS 包含 `pending`、`active` 和 `retiring` 公钥。轮换顺序固定为：

1. 创建新密钥并进入 `pending`，立即通过 JWKS 发布公钥。
2. 等待不少于 JWKS 缓存时间后，将新密钥置为 `active`，旧密钥置为 `retiring`。
3. 旧密钥继续出现在 JWKS 中，直到所有用旧密钥签发的 Token 和 Back-Channel Logout Token 都超过有效期及约定的 JWKS 缓存时间，再置为 `retired` 并从 JWKS 移除。

紧急撤销允许立即把泄露密钥置为 `revoked`，停止签名并从 JWKS 移除，同时启用新的 `active` 密钥；这会使旧密钥签发的 Token 在自然过期前验证失败，审计记录该影响。

### 管理权限、审计与登录防护

中心服务保存管理员角色及分配关系：

- 目录管理员管理用户、组、域、AD 同步配置和用户凭据状态。
- 身份平台管理员管理 issuer、认证策略、OIDC 配置、签名密钥、审计查询和角色分配。
- 应用管理员只能管理分配给自己的应用的 issuer 客户端、scope 和秘密轮换。

角色分配变更要求身份平台管理员身份、WebAuthn 重新认证和审计；工作负载凭据不能作为管理员凭据。

中心服务保存一张只追加的审计表，所有模块共用，不再按服务拆分。审计记录包含时间、issuer、操作人 `person_id` 或客户端、动作、对象标识、结果、失败原因代码和跨操作关联标识，不包含密码、客户端秘密、授权码、Token、Cookie 或私钥。改变授权、客户端、密钥、角色和用户安全状态的审计写入与状态变更在同一事务提交；审计写入失败时操作失败。审计查询只读，不提供更新或删除接口；清理由独立维护账号按部署保留策略执行。

登录失败和重置操作按 issuer、已解析的人员和来源地址限流。默认同一人员在 15 分钟内连续失败 5 次后锁定 15 分钟，重复失败延长至最长 1 小时；成功登录清除失败计数，管理员可以解锁。账号不存在、已停用和密码错误使用相同的外部错误响应，避免枚举人员和状态。Token、UserInfo、撤销、introspection 和授权端点同样执行按客户端和来源地址的请求限流，默认每 IP 每分钟 120 次、每客户端每分钟 600 次。

管理员管理接口强制 WebAuthn 重新认证。普通用户默认使用密码登录，WebAuthn 凭据保存在中心服务，并可用于用户主动重新认证和声明需要 `acr=webauthn` 的客户端。

## 对象与归属

中心服务独占一个 PostgreSQL 数据库。表按身份与目录、会话、OIDC 三个领域组织，由中心服务统一初始化 schema；Portal 和 Syncer 不连接数据库。原先三处同结构的 `audit_events` 合并为一张只追加审计表。根密钥保存在中心服务器受限权限的文件中，以只读方式挂载给中心服务。

| 对象 | 权威归属 | 关键关系 |
| --- | --- | --- |
| 人员与人员属性 | 中心服务：身份与目录模块 | 一个不可变 `person_id`，关联账号状态和目录属性 |
| 凭据、安全版本与管理员角色 | 中心服务：身份与目录模块 | 每次凭据或安全操作递增版本；会话、授权和角色判断引用版本 |
| WebAuthn 凭据 | 中心服务：身份与目录模块 | 绑定 `person_id`，用于重新认证和管理权限判断 |
| 组、组成员与域 | 中心服务：身份与目录模块 | 通过明确映射成为客户端声明，不自动成为业务权限 |
| 浏览器会话 | 中心服务：会话模块 | 属于一个 issuer 和一个人员，可撤销并可过期 |
| 登录限流与锁定 | 中心服务：会话模块 | 按 issuer、人员、来源地址共享状态 |
| issuer 配置 | 中心服务：OIDC 模块 | 对应一个公开 origin，拥有独立策略和密钥 |
| 应用与 issuer 客户端 | 中心服务：OIDC 模块 | 一个应用可以有多个 issuer 客户端注册，秘密和回调独立 |
| 客户端秘密 | 中心服务：OIDC 模块 | 只保存摘要，支持当前、下一个和退役状态 |
| 授权请求、授权码与同意 | 中心服务：OIDC 模块 | 绑定 issuer、客户端、人员、scope 和会话 `sid` |
| 授权与 refresh token | 中心服务：OIDC 模块 | 绑定原授权、issuer 和会话 `sid`，可单独或按授权撤销 |
| 签名密钥与 JWKS | 中心服务：OIDC 模块 | 属于一个 issuer，具有发布、使用、退役和撤销状态 |
| Back-Channel Logout 任务 | 中心服务：OIDC 模块 | 绑定会话、客户端和退出事件，可重试 |
| 审计事件 | 中心服务统一审计表 | 只追加，记录本中心事件，与状态变更同事务 |

`person_id` 不可变、不复用，删除后保留占用。`security_version` 只增不减，在停用、删除、修改或重置密码、移除 WebAuthn 凭据时于同一事务递增。会话校验、授权码签发与兑换、refresh、UserInfo 和 introspection 每次都校验人员当前状态与安全版本。

## 状态轴

- 人员：启用、停用、删除；删除保留 `person_id` 占用。安全版本只增加，不因重新启用回退。
- 浏览器会话：有效、过期、撤销。重新认证可以更新认证时间与等级，不静默提高，不延长绝对期限。
- 授权请求：待登录、待确认、已批准、已拒绝、过期。
- 授权码：有效、已兑换、过期、失效。重复兑换会失效并撤销已签发 Token。
- 授权：有效、撤销、过期。refresh token 轮换后旧值进入已使用状态，复用导致整个授权撤销。
- refresh token：当前、已使用、撤销、过期。
- 客户端：启用、停用；秘密具有当前、下一个、退役状态。
- 签名密钥：待发布、活动、退役中、已退役、已撤销。每个 issuer 同时最多一个活动密钥。
- Back-Channel Logout 任务：待发送、重试中、已送达。撤销状态不随发送结果回退。

## 操作归属

- 用户登录、重新认证、确认或拒绝授权、退出由 Portal 提供页面，中心服务的会话模块和 OIDC 模块完成状态转换。
- 停用用户、删除用户、修改或重置密码、移除 WebAuthn 凭据由目录管理员在中心管理接口执行；该模块递增安全版本并写入审计。
- 应用与客户端登记、scope 和 Redirect URI 变更、秘密轮换、同意和信任级别变更由身份平台管理员或获授权的应用管理员执行。
- 密钥生成、发布、切换、退役和紧急撤销由身份平台管理员通过中心服务的 OIDC 管理接口执行并记录审计。
- Token 兑换、刷新、撤销、introspection、UserInfo 和退出由中心服务的 OIDC 模块标准端点处理；依赖方本地会话由依赖方根据通知或撤销结果处理。
- 目录与凭据期望状态由各域 Syncer 通过域级 syncer key 拉取并写入本域 AD；Syncer 不参与登录和 OIDC 协议。
- 审计查询由身份平台管理员只读查询；审计清理由部署策略指定的维护账号执行。

## 主要流程

### 登录

办公终端访问本城 Portal 登录页；Portal 将凭据提交转发到中心服务。中心校验用户名、密码、用户状态和登录锁定，创建属于当前 issuer 的服务端会话，设置 `adscope_session` Cookie 并返回元数据与 CSRF 令牌。会话令牌不出现在 JSON、页面存储、URL、日志或审计中。

### OIDC 授权

依赖方通过本城 Portal 访问 `/.well-known/*` 与 `/oauth2/*`。中心服务按工作负载凭据确定 issuer，处理 Discovery、JWKS、授权请求、登录与同意、授权码兑换、refresh 轮换、UserInfo、撤销、introspection 和退出。

### 管理

管理员从本城 Portal `/admin` 进入。管理接口按默认 15 分钟的 WebAuthn 重新认证窗口校验会话、角色和重新认证；写操作要求 CSRF。管理角色分为目录管理员、身份平台管理员和应用管理员。

### 目录同步

每个域的 Syncer 使用该域独立的 syncer key 访问中心同步接口，按域 revision 分页拉取目录和凭据期望状态并写入本域 AD。同步方向固定为中心到 AD，AD 内的人工修改不回写中心。

### 撤销与退出

会话撤销在同一数据库事务中失效会话及关联授权、refresh token，并生成 Back-Channel Logout 持久任务。RP-Initiated Logout 只结束当前 issuer 的会话；人员安全版本变化或管理员撤销全部会话时，撤销该人员全部 issuer 的会话、授权与 refresh token。Back-Channel 通知失败只重试通知，不回退本地撤销。

## 工程结构

```text
adscope/
├── core/                  # Core 中心服务：身份与目录、会话、OIDC、HTTP 接口、维护任务
│   └── src/
│       ├── identity/      # 身份与目录服务逻辑
│       ├── session/       # 会话、重新认证、限流与撤销
│       ├── oidc/          # 协议、客户端、密钥与 token
│       ├── routes/        # HTTP 接口适配
│       ├── config.rs
│       └── state.rs
├── crates/
│   ├── issuer/            # issuer 规范化和工作负载凭据映射
│   ├── protocol/          # 仅跨进程契约（Syncer 同步）
│   └── store/             # 唯一 schema、identity/session/oidc 持久化
├── portal/                # 城市入口；web/ 为 Nuxt 源码，static/ 为构建产物
├── syncer/                # 域内 AD 同步
└── deploy/{core,portal,syncer}/
```

- 部署产物只有 Core 镜像、Portal 镜像和 Syncer MSI。没有独立的 `session/`、`oidc/` crate、镜像、端口、数据库或部署模板。
- 跨进程契约只放在 `crates/protocol`；进程内共享类型留在所属模块，不为进程内调用构造 HTTP DTO。
- 单个工程源码与测试文件按含空行总行数不超过 450 行；超过时按领域和职责拆分文件与子目录。构建产物和锁文件不纳入。
- 旧五服务目录、内部端点、`INTERNAL_SERVICE_KEY`、`SESSION_URL`、`OIDC_URL`、旧环境变量和 `employee_id` 全部删除，不保留双轨。

## 配置与部署

中心服务使用一个 PostgreSQL 数据库。配置包括数据库连接、issuer 列表、Portal 工作负载凭据（issuer=key）、根密钥文件路径、密码哈希与加密配置、会话/OIDC TTL、限流与重新认证窗口和 bootstrap 管理员。根密钥文件以只读卷挂载。

每个城市的 Portal 只需要 `PUBLIC_ISSUER`、`CENTER_URL`、本 issuer 的 `WORKLOAD_KEY`，以及监听、TLS 证书、静态资源目录和可选的登录/管理页面开关。Portal 不再配置多个上游地址或多个服务的工作负载凭据。

Syncer 按域配置中心地址、域标识、域 syncer key 和本域 AD 连接参数，以 Windows 服务运行。部署时将 PostgreSQL 数据与根密钥文件作为一组备份和恢复；缺少任一部分都无法恢复 OIDC 私钥。

## 影响面

- 代码：中心服务吸收会话和 OIDC 模块，`crates/store` 吸收全部持久化，`crates/protocol` 收缩为跨进程契约；顶层 `session/`、`oidc/` 目录删除；Portal 改为单一中心上游。
- 数据：一个 PostgreSQL 数据库、一个 schema，表按身份与目录、会话、OIDC 三个领域组织，统一一张 `audit_events`；不迁移开发数据，直接重建 schema。
- 配置：中心配置合并为一份；Portal 只保留 `PUBLIC_ISSUER`、`CENTER_URL`、`WORKLOAD_KEY` 及监听/TLS/静态目录；三组上游地址、三组工作负载凭据、内部服务密钥和旧环境变量删除。
- 部署：部署模板从 Core/Portal/Session/OIDC/Syncer 收敛为 Core/Portal/Syncer；发布工作流只构建 Core 镜像、Portal 镜像和 Syncer MSI。
- 文档：README、指南、参考文档、系统架构图和验收记录按三部署、单库、进程内模块和 450 行门禁更新。
- 测试：Session/OIDC 契约测试迁入中心测试目录，补齐单库事务、同事务撤销和失败关闭验证；不再验证独立服务端口或内部 HTTP。

## 现状替换映射

| 当前实现 | 目标 |
| --- | --- |
| 独立 `session/`、`oidc/` crate、Dockerfile、端口、数据库和 compose | 合并为 `core` 内部模块；删除独立服务与部署模板 |
| Core/Session/OIDC 三套 PostgreSQL 数据库与账号 | 一个中心数据库，按领域组织表和持久化模块 |
| 三套内部 HTTP 接口和 `INTERNAL_SERVICE_KEY` | 中心进程内直接调用；删除内部端点与密钥 |
| 会话撤销 outbox 跨服务通知 OIDC | 同库事务内直接撤销；仅保留对依赖方的 Back-Channel Logout 任务 |
| Portal 的 `CORE_URL`、`SESSION_URL`、`OIDC_URL` 和三组工作负载凭据 | 单一 `CENTER_URL` 和一个本 issuer 的 `WORKLOAD_KEY` |
| 五个发布包/镜像（Core、Portal、Session、OIDC、Syncer） | 三个部署产物（Core、Portal、Syncer） |
| 三张重复的 `audit_events` 表 | 一张统一审计表 |
| 五服务 DTO 和内部接口类型 | 删除或收回到中心模块；`crates/protocol` 只保留跨进程契约 |
| 多处超过 450 行的源码和测试文件 | 按职责拆分，纳入 450 行验收门禁 |

## 安全边界与失败模式

- Portal 是信任组件。TLS 在 Portal 终止时，Portal 能看到本城用户提交的凭据和会话 Cookie；它不持有数据库、签名私钥、客户端秘密或其他 issuer 的工作负载凭据，失陷影响限于本城入口。
- 中心服务位于公网，但没有浏览器入口。所有进入 issuer 命名空间的请求需要有效的工作负载凭据；管理动作另需有效会话、角色、WebAuthn 重新认证和 CSRF。
- Syncer 失陷时只能使用本域 syncer key 和本域 AD 写权限，不接触会话、OIDC 密钥或其他域。
- 中心主机或 root 权限被攻破时，数据库、会话和签名私钥一起失守；单机单进程无法抵御这一层攻击。设计通过最小暴露面、根密钥只读挂载、私钥加密、每 issuer 凭据、安全版本撤销和审计降低影响，不依赖拆进程或网络隔离。
- 网络位置不提供权限。管理入口可以位于城市 Portal；三个 Portal 是否对公网可达不改变中心的服务端校验。
- 数据库不可用时拒绝登录、重新认证、授权码签发、refresh、UserInfo 和 introspection；不缓存旧的安全版本继续授权。
- 根密钥缺失、不可读或活动签名密钥无法解密时，中心服务拒绝启动，不生成临时密钥，不回退到其他 issuer 或密钥。
- 中心服务不可用时，三个城市的登录和需要当前状态的 OIDC 操作失败关闭；Portal 不本地签发 Token 或绕过确认；已签发的短时 access token 在过期前可能仍通过资源服务的本地校验；即时撤销通过 UserInfo、refresh、introspection 和短过期体现。
- Portal 不可用时只影响该城市入口；issuer 配置、会话和授权状态保持原状。
- Back-Channel Logout 或异步任务发送失败时保留持久任务重试；本地会话和授权已经撤销，不因通知失败恢复。
- 日志、审计、错误响应、页面存储不得包含密码、客户端秘密、授权码、Token、Cookie 或私钥。

## 不变量

- 部署形态为一个中心服务、一个 PostgreSQL 数据库、一个根密钥文件；部署单元只有 Core、Portal、Syncer。
- 三个城市 Portal 的公开 origin 各是一个 issuer；中心公网地址不是 issuer，不提供登录页面或 OIDC 元数据。
- 中心只按工作负载凭据确定 issuer，不信任 `Host`、`Forwarded` 或请求体中的 issuer；无有效凭据的请求不能进入 issuer 命名空间。
- `person_id` 和签发后的 `sub` 不修改、不复用；OIDC 人员身份按 `(iss, sub)` 区分。
- 客户端只在登记的 issuer 上有效；授权码、refresh token 和 access token 不能跨 issuer 兑换或使用。
- ID Token 的 `aud` 只指向登录客户端；access token 的 `aud` 只指向本次授权登记的资源。
- 管理员写操作要求有效会话、管理员角色、WebAuthn 重新认证和 CSRF；管理员读操作不要求 CSRF；不依赖网络位置或隐藏页面。
- `security_version` 递增后，旧会话、授权码、refresh token 以及 UserInfo/introspection 判断全部失效；撤销不因外部通知失败而回退。
- 数据库、根密钥、活动签名密钥或必需状态不可用时失败关闭，不降级。
- 高风险状态变更与审计记录在同一事务提交，审计只追加。
- 三个城市在办公终端不能访问公网时，都能通过本城 Portal 完成登录、授权、退出和管理。
- 工程源码和测试文件均不超过 450 行；独立 Session/OIDC 服务目录、端点、配置和数据库表全部删除。

## 验证

- 三个 issuer 分别完成端到端授权码流程：登录、同意、Token 兑换、UserInfo GET 和 POST、ID Token 校验、退出；办公终端无需访问公网。
- 使用两套独立 OIDC 客户端实现验证 Discovery、JWKS、public 与 confidential client、`client_secret_basic` 和 `client_secret_post`、PKCE S256、错误响应和 issuer 元数据一致性。
- 验证授权码重放、错误 PKCE、非法 Redirect URI、跨 issuer 兑换、跨 audience 使用、客户端停用、用户停用、删除和改密后的撤销。
- 验证 refresh token 轮换、过期、撤销、旧值复用检测和整个授权撤销；验证 introspection 在过期、撤销和版本不一致时返回非活动。
- 验证 RP-Initiated Logout 清除当前 issuer 会话并使当前会话的 refresh token 失效，Back-Channel Logout 成功送达及失败重试，其他 issuer 会话不受影响。
- 验证停用、删除、改密、移除 WebAuthn 凭据和安全版本变化使该人员全部 issuer 的旧 Cookie、授权码和 refresh token 失效。
- 验证签名密钥预发布、切换、退役和紧急撤销全周期，旧 Token 在窗口内验证通过，窗口后旧公钥移除，泄露密钥立即失效。
- 验证中心服务重启后会话、授权码、同意、refresh token 和撤销状态保持一致；验证单库事务内的会话与授权撤销。
- 验证管理员角色隔离、应用管理员范围限制、管理操作 WebAuthn 重新认证、登录失败锁定和解锁。
- 注入数据库、根密钥、签名密钥和 Back-Channel Logout 故障，确认失败关闭与重试边界，没有 Portal 本地签发或绕过路径。
- 扫描日志、审计、错误响应和配置，确认不含密码、客户端秘密、授权码、Token、Cookie 和私钥；验证审计能重建登录、授权、客户端、密钥和管理操作。
- 在三个城市网络分别验证：办公终端不能访问公网时仍可完成登录和授权；中心公网地址无有效工作负载凭据时协议路径被拒绝或返回 `404`；Portal 只注入本 issuer 凭据。
- 扫描工程源码和测试文件，确认没有超过 450 行的文件；独立 `session/`、`oidc/` 服务目录、端点、配置和数据库表不存在。

## 回退

系统尚未投入使用，没有需要保留或迁移的数据。实现时直接删除旧 schema 并重建数据库，删除旧接口和旧配置。回退通过恢复重构前的代码版本并重建开发数据库完成，不保留兼容表或双轨实现。

投入使用后，三个 issuer 地址固定，同一个 issuer 不能同时由两套实现签发或校验 Token。回退前先停止该 issuer 的新授权并等待未兑换授权码过期，保留会话、同意、授权、撤销记录和签名密钥，或明确撤销这些状态后再切换实现。已经签发的 `sub` 不得改变，已经记录的撤销不得通过删除数据库记录恢复，旧公钥在相关 Token 失效前不得删除。
