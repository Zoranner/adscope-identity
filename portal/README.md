# Adscope Portal

`adscope-portal` 是各城市入口：托管 Nuxt 静态页面，并把协议和管理请求转发到唯一的中心服务。Portal 不持有签名私钥、客户端秘密、数据库连接或服务端会话状态。

## 职责

- 托管 `/login`、`/authorize`、`/me`、`/admin/*` 等页面。
- 将 `/api/*`、`/oauth2/*`、`/.well-known/*` 转发到 `CENTER_URL` 指向的唯一中心服务。
- 其他路径返回 Portal 静态资源。

每个 Portal 的公开 HTTPS origin 是稳定 issuer。同一 origin 的多个副本复用同一个 `PUBLIC_ISSUER`；不同公开 origin 必须分别部署。

## 配置

| 变量 | 必填 | 说明 |
| --- | --- | --- |
| `CENTER_URL` | 是 | 中心服务的 HTTPS origin |
| `WORKLOAD_KEY` | 是 | 本 issuer 访问中心服务的工作负载凭据 |
| `PUBLIC_ISSUER` | 是 | 本 Portal 的公开 HTTPS origin |
| `LISTEN_ADDR` | 否 | 默认 `0.0.0.0:18086` |
| `WEB_ROOT` | 否 | 静态资源目录；默认 `portal/static` 或 `portal/web/.output/public` |
| `LOGIN_ENABLED` | 否 | 默认 `true`；关闭时登录与授权页面返回 `403` |
| `ADMIN_ENABLED` | 否 | 默认 `true`；关闭时 `/admin*` 与 `/api/admin/*` 返回 `403` |
| `TLS_CERT_FILE` / `TLS_KEY_FILE` | 否 | 成对设置时 Portal 自己终止 TLS；只设置一项启动失败 |

`PORTAL_ACCESS_KEY`、`CORE_URL`、`SESSION_URL`、`OIDC_URL`、`CORE_WORKLOAD_KEY`、`SESSION_WORKLOAD_KEY`、`OIDC_WORKLOAD_KEY` 和 `INTERNAL_SERVICE_KEY` 已废弃并在启动时拒绝。`WORKLOAD_KEY` 至少 32 个可打印 ASCII 字符且不能包含逗号，并登记在中心服务的 `PORTAL_WORKLOAD_KEYS` 中。

## 请求头与同源校验

- Portal 丢弃客户端提交的 `Host`、`x-adscope-workload-key`、`x-adscope-session-token`、`x-adscope-internal-key`、`x-adscope-client-ip` 及 hop-by-hop 头。
- 向中心服务注入本 Portal 配置的单一工作负载凭据；从 `adscope_session` Cookie 提取不透明令牌作为 `x-adscope-session-token`；注入连接来源 IP。
- 对会改变状态且携带会话 Cookie 的浏览器请求要求存在并匹配本 Portal 的公开 HTTPS `Origin`；重复、非法或跨站 `Origin` 一律拒绝。
- 不根据 `Host` 或 `Forwarded` 推导 issuer；中心服务根据工作负载凭据反查 issuer。

## 本地运行与静态资源

前端源码在 `portal/web`，修改后执行：

```text
bun run --cwd portal/web typecheck
bun run --cwd portal/web build
```

将生成结果同步到 `portal/static` 后由 Portal 镜像托管。本地运行：

```text
cargo run -p adscope-portal
```

部署说明见 [deploy/portal/README.md](../deploy/portal/README.md) 和 [运行与部署说明](../docs/guide/deployment.md)。
