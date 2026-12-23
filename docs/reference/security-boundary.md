# 安全实现边界

## 入口与工作负载身份

- Cookie 只在 Portal 公开 origin 生效，不设置 `Domain`，不同 issuer 的浏览器不会互相发送。
- Portal 向 Core 转发时丢弃客户端提供的 `Host`、`x-adscope-workload-key`、`x-adscope-session-token`、`x-adscope-client-ip`、`x-adscope-internal-key` 及 hop-by-hop 头，改用本 Portal 配置值和从 Cookie 提取的会话令牌。
- Core 只配置一组 `PORTAL_WORKLOAD_KEYS`，按 key 常量时间比较反查 issuer，不使用 `Host`、`Forwarded`、`X-Forwarded-Host` 或查询参数。
- 工作负载凭据只表明 Portal 与 issuer 的入口关系，不代表管理员权限。

## 会话边界

- 会话令牌为至少 256 位随机值，仅通过 `adscope_session` Cookie 传递，JSON 只返回会话元数据与 CSRF 令牌。
- Cookie 属性为 `Secure`、`HttpOnly`、`SameSite=Lax`、`Path=/`；`adscope_session_token` 不以 URL、page storage 或响应体保存。
- 中心数据库的 `sessions` 表只保存令牌 SHA-256 摘要、`sid`、issuer、`person_id`、认证时间、`acr`、`amr`、安全版本、有效期、CSRF 和撤销时间。
- 会改变状态的浏览器请求必须通过 Portal 的 `Origin` 校验，并携带当前会话的 `x-adscope-csrf-token`；登录、密码重新认证和 WebAuthn 重新认证后 CSRF 轮换。
- 不存在 `/internal/*` 内部接口或内部服务密钥；身份、会话和 OIDC 在 Core 进程内直接调用。会话撤销与关联授权、Token 撤销、Back-Channel Logout 任务和审计在同一数据库事务完成。

## 认证与权限

- 用户密码只在 Core 的身份模块校验；会话与 OIDC 模块不缓存密码或密码哈希。
- WebAuthn 仅支持 ES256（P-256）与 `none` attestation，要求 UP 与 UV；挑战 5 分钟有效、一次使用，绑定人员、issuer 与用途；断言签名计数器必须递增。
- 管理员角色保存在 Core：`directory_admin`、`identity_platform_admin`、`application_admin`（可绑定 application 记录 ID）。
- 管理接口要求当前 issuer 的有效会话、管理员角色与最近 15 分钟内的 WebAuthn 重新认证。`MANAGEMENT_TOKEN` 与共享管理会话已删除。
- 密码修改、密码重置、用户停用/删除、移除 WebAuthn 凭据和管理员撤销全部会话会递增 `security_version`；会话验证、授权码兑换、refresh、UserInfo、introspection 都读取当前安全版本，失败即拒绝。
- 用户停用/删除后旧会话不会恢复；重新启用不会降低安全版本。

## OIDC 协议边界

- 所有授权请求必须 PKCE S256；只支持 Authorization Code 与 `response_mode=query`。`redirect_uri` 与登记值精确匹配。
- 授权码单次有效；重复兑换撤销由该码签发的授权。refresh token 轮换，旧值复用撤销整个授权。
- ID Token 的 `aud` 为 `client_id`，access token 的 `aud` 为本次授权登记的 resource 或本 issuer 的 UserInfo 地址。
- Introspection 调用方必须是 confidential client 且 `can_introspect=true`；只能查询面向自己 audience 的 Token，越权返回 `401`。
- `groups` 声明只在客户端登记了 `allowed_groups` 映射且获得 `groups` scope 时输出交集；不签发全局角色声明。
- 签名私钥由 Core 的 OIDC 模块生成，AES-256-GCM 加密入库，AAD 绑定 `issuer|kid`；根密钥仅从受限文件加载。每个 issuer 独立密钥，同一 issuer 只有一个 active 密钥。
- 令牌端点拒绝查询参数中的客户端凭据；所有协议响应使用 `Cache-Control: no-store`。

## 日志与审计

- 审计记录包含时间、issuer、操作人/客户端、动作、对象、结果、原因代码；不包含密码、客户端秘密、授权码、Token、Cookie 或私钥。
- 高风险状态变更（用户安全状态、角色、客户端、密钥、授权、同意）的业务写入与审计写入在同一数据库事务提交；失败时操作失败。
- 异步 Back-Channel Logout 通过持久任务重试，间隔最长 1 小时；首次失败和最终送达写入审计，后续重试不重复写失败审计；撤销状态不因通知失败回退。

## 网络边界

- Core 公网地址不登记为 issuer，不提供登录入口；没有有效工作负载凭据时，协议路径返回 `404`。
- Core 的 HTTP 端口只对 Portal 和受信反向代理开放；Syncer 只访问 Core 的 `/api/syncer/*` 同步接口。
- 面向不受信网络的 Portal 必须设置 `ADMIN_ENABLED=false`；内网管理入口按受信网络和防火墙策略限制。
