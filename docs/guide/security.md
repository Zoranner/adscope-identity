# 安全要求

## 信任边界

- 浏览器只访问本城 Portal。Portal 公开 HTTPS origin 是 issuer；不同 issuer 不共享 Cookie、会话、客户端或密钥。
- 公共 Core 地址不是 issuer。Core 不托管登录页面；所有进入 issuer 命名空间的请求都必须携带有效的工作负载凭据，否则协议路径返回 `404`。
- Core 是唯一中心服务，身份与目录、会话、OIDC 和管理接口在同一个进程内直接调用；不存在独立的 Session/OIDC 服务、内部 HTTP 接口或内部服务密钥。
- 每个 Portal 只持有本 issuer 的一个工作负载凭据。Core 按该凭据反查 issuer，不使用 `Host`、`Forwarded`、`X-Forwarded-Host` 或查询参数判断 issuer。
- Portal 是信任组件；失陷时影响本城入口的浏览器请求，但不持有数据库凭据、签名私钥、客户端秘密或其他 issuer 的工作负载凭据。

## 浏览器会话

- Cookie 名固定为 `adscope_session`，值为至少 256 位随机不透明令牌；服务端只保存 SHA-256 摘要。
- Cookie 属性固定为 `Secure`、`HttpOnly`、`SameSite=Lax`、`Path=/`，不设置 `Domain`。
- 会话令牌不出现在 JSON 响应体、URL、页面存储、日志或审计中。
- 会话默认空闲 1 小时、绝对 12 小时；重新认证更新认证时间和等级，不延长绝对期限。
- 会改变状态的浏览器请求由 Portal 校验同源 `Origin`，并由 Core 校验绑定当前会话的 CSRF 令牌。登录和重新认证后 CSRF 令牌轮换。

## 身份与撤销

- Core 为每个人员维护只增不减的 `security_version`。停用、删除、修改或重置密码、移除 WebAuthn 凭据时在同一事务递增版本。
- 会话校验、授权码兑换、refresh、UserInfo 和 introspection 都读取当前人员状态与安全版本；版本不一致、人员停用或删除时立即失效。
- WebAuthn 凭据只支持 P-256 / ES256 与 `none` attestation，挑战一次有效并绑定 issuer、人员与用途；验证要求用户在场和用户验证。
- 管理接口要求有效会话、管理员角色以及最近 15 分钟内完成的 WebAuthn 重新认证。`MANAGEMENT_TOKEN` 和共享管理会话已移除。
- 登录失败默认 15 分钟内 5 次锁定 15 分钟，重复失败延长至最长 1 小时；账号不存在、停用和密码错误使用相同响应。用户名和来源 IP 计数保存在中心数据库。
- 会话撤销在同一数据库事务中失效会话、关联授权、refresh token 和 access token，并写入 Back-Channel Logout 持久任务与审计；通知失败不回退本地撤销。

## OIDC 安全

- 只支持 Authorization Code + PKCE S256、精确匹配 Redirect URI 和 `state`/`nonce`。拒绝隐式流程、密码授权、Device Authorization、PAR、JAR、动态客户端注册和 Front-Channel iframe Logout。
- 授权码单次有效（默认 120 秒）；重复兑换撤销由该授权码签发的 Token。refresh token 每次轮换，旧值复用撤销整个授权链。
- 每个 issuer 使用独立 RSA 2048 RS256 签名密钥与 JWKS；私钥用 AES-256-GCM 加密存库，根密钥只从受限文件读取。
- 根密钥缺失、不可读或活动密钥无法解密时服务拒绝启动，不生成临时密钥。签名密钥轮换必须经过 JWKS 发布、等待缓存后再切为 active；旧公钥保留到相关 Token 过期。
- 客户端秘密只在下发时显示一次，数据库只保存摘要，支持 current/next/retired 状态。秘密不得放入查询参数、日志或审计。
- OIDC 客户端和来源 IP 受数据库持久化限流约束；默认每 IP 120 次/分钟、每客户端 600 次/分钟。
- Token、授权码、Cookie 和私钥不得进入日志、审计、错误响应或页面存储。所有协议响应使用 `Cache-Control: no-store`。
- 日志与审计不得包含密码、客户端秘密、授权码、Token、Cookie 或密钥。

## 审计

- 中心服务在唯一的 PostgreSQL 数据库中保存一张只追加的 `audit_events` 表，记录时间、issuer、操作人或客户端、动作、对象、结果和失败原因。
- 改变授权、客户端、密钥、角色和用户安全状态的审计与状态变更在同一事务提交；审计写入失败时操作失败。
- Back-Channel Logout 等异步动作使用持久任务重试，最长间隔 1 小时；首次失败和最终送达写入审计，本地撤销不因通知失败回退。
- 审计查询只读，不提供业务更新或删除接口；清理由独立维护账号按部署保留策略执行。

## 部署要求

- 生产环境必须替换所有示例密码和密钥，使用高熵随机值并限制配置文件权限。
- Core 独占一个 PostgreSQL 数据库；Portal 与 Syncer 不持有数据库凭据。
- Core 的 HTTP 监听端口只对 Portal 或受信反向代理开放，不直接暴露浏览器入口；不被信任的网络中的 Portal 必须关闭管理页面（`ADMIN_ENABLED=false`）。
- TLS 终止可在 Portal 自身或前置代理完成；公开 issuer 必须保持 HTTPS origin 稳定。
- 根密钥文件以只读卷挂载给 Core；缺失、不可读或无法解密活动签名密钥时拒绝启动。
