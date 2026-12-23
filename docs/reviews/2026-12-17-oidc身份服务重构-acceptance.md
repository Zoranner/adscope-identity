# Adscope OIDC 身份服务重构验收

## 结论

实现与 [OIDC 身份服务设计](../specs/2026-12-15-oidc身份服务-design.md) 和 [重构计划](../plans/2026-12-15-oidc身份服务重构.md) 的三部署目标一致：部署单元收敛为 Core、Portal、Syncer；Core 进程内合并身份与目录、会话、OIDC、接口和维护任务；使用一个 PostgreSQL 数据库、一个 schema 初始化入口、一张统一审计表和一个根密钥。会话撤销与关联授权、Token 撤销、Back-Channel Logout 任务和审计在同一数据库事务内完成，工程源码与测试文件全部不超过 450 行。

格式、Clippy、workspace / store / protocol 测试、PostgreSQL 契约测试、前端类型检查、构建与静态产物一致性检查均通过。2026-12-21 使用 `openid-client 6.9.1` 与 `Authlib 1.9.12` 在当前三部署 Core 路由上补验了 Discovery、JWKS、PKCE、授权码、Token、refresh 轮换、UserInfo、introspection 和撤销互操作。2026-12-23 修正 Back-Channel Logout 重试退避上限为 1 小时，并将失败审计限定为首次失败，重试成功保留送达审计。真实三城市网络、Docker 镜像构建运行、真实 AD 域、真实浏览器与实体安全密钥以及生产故障注入未在本机重新执行，列为未覆盖环境验收。

## 依据

- 设计文档与重构计划确定的最终状态、非目标和验证方式。
- 验收对象为基于 `bab1932` 的三部署重构工作树，重构改动已拆分为提交；首次验收日期为 2026-12-18，第三方客户端互操作补验日期为 2026-12-21，Back-Channel Logout 退避与审计补验日期为 2026-12-23。
- 当前工作树中的源码、数据库 schema、部署模板、发布工作流、测试与文档。

## 边界

- 未执行 Docker 镜像实际构建与容器运行；本机没有 Docker，仅使用 Bun YAML 解析校验了 Compose 与发布工作流定义。
- 未在三个城市真实办公网络验证断网办公电脑、网络 ACL、内网 HTTPS 反向代理和公网 Core 地址访问边界。
- 未使用真实浏览器与实体安全密钥执行 WebAuthn 注册、重新认证和页面交互验收。
- 未联调真实 AD 域、Syncer 主机、Windows 服务和长时间运行。
- 未做生产部署级进程重启、高并发压力、故障注入和备份恢复演练。
- 第三方 OIDC 客户端互操作在临时互操作实例上完成：实例使用当前 `adscope-core` 的 `build_router` 与 PostgreSQL，身份和会话由测试替身提供，经临时 HTTPS 代理注入 Portal 工作负载凭据；未使用真实 Portal 进程、真实浏览器登录页或真实身份存储。
- 2026-10-21 的历史设计/计划文档保留其历史 `employee_id` 术语；当前源码、数据库 schema、部署模板、现行参考文档和操作指南中不存在该标识。
- 验收阶段未推送、打标签、发布镜像或部署。

## 验收标准

| 编号 | 验收标准 |
| --- | --- |
| R1 | 部署单元只有 Core、Portal、Syncer；顶层 `session/`、`oidc/` crate、镜像、端口、部署模板和独立数据库不存在；Core 内按身份与目录、会话、OIDC、接口和维护模块组织。 |
| R2 | Portal 只配置 `CENTER_URL`、`PUBLIC_ISSUER`、`WORKLOAD_KEY` 等单上游选项，把 `/api/*`、`/oauth2/*`、`/.well-known/*` 统一转发到 Core；旧三组上游地址和工作负载变量被拒绝。 |
| R3 | 三个城市 Portal 各自公开 HTTPS origin 是稳定 issuer；Core 不是 issuer，无有效工作负载凭据的协议路径返回 `404`；Core 只按 `x-adscope-workload-key` 反查 issuer，不信任 Host 或 Forwarded；跨 issuer 会话、客户端、授权、Token 和密钥隔离。 |
| R4 | 一个 PostgreSQL 数据库、一个 schema 初始化入口、一张统一 `audit_events` 表和一个根密钥文件；不存在跨服务 outbox、内部 HTTP 接口或内部服务密钥。 |
| R5 | 人员只使用不可变 `person_id`；删除后标识不可复用、用户名可重新绑定；安全版本在停用、删除、改密、重置密码、移除 WebAuthn 凭据和管理员撤销全部会话时递增；当前实现与现行文档不引入 `employee_id`。 |
| R6 | 浏览器只持有不透明随机会话 Cookie；服务端只保存摘要；Cookie 使用 `Secure`、`HttpOnly`、`SameSite=Lax`、`Path=/`；实现登录、密码/WebAuthn 重新认证、空闲与绝对期限、同源 CSRF、登录限流与锁定、管理员解锁；会话撤销与关联授权、Token 撤销、Back-Channel 任务和审计在同一数据库事务完成。 |
| R7 | WebAuthn 注册和断言绑定 issuer、人员和一次性挑战，要求 UP 与 UV，校验 ES256 签名和计数器；管理员角色按目录、身份平台和应用范围隔离，管理写操作要求最近 15 分钟内的 WebAuthn 重新认证。 |
| R8 | OIDC 实现 Discovery、按 issuer JWKS、Authorization Code + PKCE S256、`client_secret_basic`、`client_secret_post`、public `none`、UserInfo GET/POST、精确 Redirect URI、refresh 轮换与复用检测、Token 撤销、introspection、RP-Initiated Logout、Back-Channel Logout 持久任务及失败重试。 |
| R9 | 每个 issuer 独立 RSA 2048 RS256 签名密钥和生命周期；私钥使用 AES-256-GCM 与只读挂载根密钥加密；根密钥轮换、错误根密钥拒绝启动和紧急撤销可验证。 |
| R10 | 授权码重放、refresh 复用、客户端停用、人员停用/删除/改密、安全版本变化、会话撤销、数据库不可用和错误根密钥均失败关闭并记录审计。 |
| R11 | Portal 丢弃客户端伪造的 Host、工作负载、会话令牌、客户端 IP 和旧内部头，注入本 issuer 的 `WORKLOAD_KEY`、会话令牌和来源 IP；校验会改变状态且携带会话 Cookie 的浏览器请求 Origin；`/api/*` 响应统一 `no-store`。 |
| R12 | Syncer 保持域级凭据、目录/凭据双通道、分页与 confirm、LDAP 389 + Kerberos 写入和本地 state 恢复语义，只访问 Core 的 `/api/syncer/*`。 |
| R13 | 部署模板只有 `deploy/core`、`deploy/portal`、`deploy/syncer`；Compose 使用单库和根密钥只读挂载；发布工作流只构建 Core 镜像、Portal 镜像和 Syncer MSI，并校验三个包版本。 |
| R14 | 全部工程源码与测试文件单个不超过 450 行；独立 `session/`、`oidc/` 目录、旧服务环境变量和非兼容历史引用不存在。 |
| R15 | 格式化、Clippy（`-D warnings`）、workspace / store / protocol 测试、前端类型检查与构建、静态产物比较、YAML 解析和 `git diff --check` 通过。 |
| R16 | PostgreSQL 契约测试验证单库 schema、原子会话/授权/Token 撤销与回滚、会话流程、OIDC 协议流程和密钥生命周期。 |
| R17 | 非目标未实现：未引入外部 IdP 或协议产品，无动态注册、Device Authorization Grant、隐式流程、密码授权、SAML、OIDC 联邦、PAR、JAR、Front-Channel Logout 或全局角色声明。 |
| R18 | 使用两套独立 OIDC 客户端实现验证 Discovery、JWKS、PKCE S256、Authorization Code、ID Token、refresh 轮换、UserInfo、introspection 和 Token 撤销互操作。 |
| R19 | 真实三城市网络、Docker 镜像构建运行、真实浏览器/安全密钥、真实 AD 同步和生产故障/并发验收到位。 |

## 逐条结果

| 编号 | 结论 | 证据与说明 |
| --- | --- | --- |
| R1 | 通过 | 根 `Cargo.toml` 成员为 `crates/issuer`、`core`、`syncer`、`portal`；`deploy/` 仅有 `core`、`portal`、`syncer`；顶层无 `session/`、`oidc/`。`core/src/` 按 `identity`、`session`、`oidc`、`routes`、`state`、`services` 组织；`core/tests/api_contract.rs` 验证 `/internal/*` 返回 `404`。 |
| R2 | 通过 | `portal/src/config.rs` 只读取 `CENTER_URL`、`PUBLIC_ISSUER`、`WORKLOAD_KEY` 等单上游选项并拒绝旧变量；`portal/src/tests.rs` 7 项测试覆盖统一转发、单凭据覆盖、会话头提取、跨源写拒绝、登录/管理门禁和静态页。 |
| R3 | 通过 | `crates/issuer` 7 项测试覆盖 HTTPS origin 规范化、重复 host 拒绝、工作负载凭据唯一绑定 issuer 和拒绝 Host 回退；`core` 路由无有效 `x-adscope-workload-key` 时对协议路径返回 `404`；OIDC 契约覆盖跨 issuer 兑换和 Token 使用拒绝。 |
| R4 | 通过 | `crates/store/src/schema.rs` 是唯一 schema 初始化入口，包含唯一 `audit_events` 定义；`core/src/main.rs` 从同一个数据库连接构造三个 store 并只初始化一次；无 `outbox_events`、`/internal/*` 或内部服务密钥。 |
| R5 | 通过 | `crates/store` 仓储测试覆盖 `person_id` 不可变、删除 tombstone、用户名重绑和标识拒绝复用；`api_session_contract` 与 OIDC 契约覆盖安全版本递增及会话/授权失效。`employee_id` 仅在设计/计划约束说明和历史 2026-10-21 文档中出现，当前实现、schema 和部署配置无命中。 |
| R6 | 通过 | `session_contract` 覆盖 Cookie 属性、CSRF、密码与 WebAuthn 重新认证、空闲/绝对期限、登录限流/锁定/解锁、第二连接共享会话和安全版本失效；`session_revocation_contract` 验证会话、授权、access/refresh token、Back-Channel 任务与审计在同一 PostgreSQL 事务提交，并验证任务冲突时整个事务回滚。 |
| R7 | 通过 | `core` 单元测试使用真实 P-256 ES256 密钥验证注册与断言，拒绝错误 origin、凭据 ID、挑战和未递增计数；`api_webauthn_contract`、`api_contract` 和仓储测试覆盖管理员角色隔离、应用管理员范围及最近 15 分钟 WebAuthn 重新认证。 |
| R8 | 通过 | OIDC 单元测试覆盖 PKCE RFC 7636 向量、Basic 凭据表单编码及 Back-Channel Logout 重试延迟序列；`oidc_contract` 覆盖 Discovery、JWKS、授权码/PKCE、Basic/Post/public `none`、精确 Redirect URI、UserInfo GET/POST、refresh 轮换与复用撤销、Token 撤销、introspection、RP-Initiated Logout、Back-Channel 签名与持久重试、重试审计去重、1 小时退避上限及跨 issuer 隔离。 |
| R9 | 通过 | `oidc_contract` 覆盖签名密钥 pending/active/retiring/revoked 状态、激活等待、紧急撤销后旧 Token 拒绝、JWKS 更新、根密钥重叠重加密、仅新根密钥重启和错误根密钥拒绝启动；`core/src/config.rs` 测试覆盖根密钥原始值/十六进制及无效值拒绝。 |
| R10 | 通过 | 协议契约覆盖授权码重放、refresh 复用、客户端停用、人员停用/删除/改密后的拒绝；会话与仓储契约覆盖安全版本变化和撤销；`session_revocation_contract` 验证失败时事务回滚；审计与状态变更同事务写入。 |
| R11 | 通过 | Portal 契约覆盖丢弃客户端伪造的 Host、工作负载、会话令牌、客户端 IP 和旧内部头，注入本 issuer 凭据、Cookie 会话令牌和来源 IP；覆盖跨源写拒绝、登录/管理门禁、静态页面托管；`portal/src/routing.rs` 对 `/api/*` 响应设置 `Cache-Control: no-store`。前端 typecheck 与 build 通过，`portal/static` 与 `portal/web/.output/public` 64 个文件完全一致。 |
| R12 | 通过 | Syncer 单元测试与 CLI、执行顺序、HTTP 客户端、日志脱敏、进程生命周期、runtime、配置契约测试全部通过；同步方向、双通道、分页与 confirm、LDAP 389 + Kerberos 写入语义未改变。 |
| R13 | 通过 | `deploy/` 只有 `core`、`portal`、`syncer`；`deploy/core/docker-compose.yml` 包含 Core 与 PostgreSQL，并以只读卷挂载 `./app/secrets:/run/secrets:ro`；`deploy/portal/.env.example` 只有 `CENTER_URL`、`WORKLOAD_KEY`、`PUBLIC_ISSUER` 等；`release.yml` 只校验/构建 `adscope-core`、`adscope-portal`、`adscope-syncer`。YAML 解析通过；实际 Docker 构建运行归入 R18 未覆盖。 |
| R14 | 通过 | 扫描 207 个工程源码与测试文件（排除构建产物、锁文件、`portal/static`、`node_modules`、`.nuxt`、`.output`、`target`），没有超过 450 行的文件；`deploy/session`、`deploy/oidc` 已删除，旧环境变量仅存在于拒绝列表、测试和文档说明中。 |
| R15 | 通过 | `cargo fmt --check`（根 workspace、store、protocol）、三套 Clippy `-D warnings`、workspace/store/protocol 测试、前端 typecheck/build、静态产物比较、YAML 解析和 `git diff --check` 全部通过。 |
| R16 | 通过 | 一次性 PostgreSQL 16.16 实例上，`postgres_contract`、`session_revocation_contract`、`session_contract`、`oidc_contract` 四项 `--ignored` 契约测试均通过。 |
| R17 | 通过 | 运行时依赖未引入外部 IdP 或协议产品；Discovery 只声明 code + refresh；未实现动态注册、Device Authorization、隐式流程、密码授权、SAML、OIDC 联邦、PAR、JAR、Front-Channel Logout 或全局角色声明。 |
| R18 | 通过 | `openid-client 6.9.1`（issuer A，`client_secret_basic`）与 `Authlib 1.9.12`（issuer B，`client_secret_post`）在当前 Core 路由和 PostgreSQL 上分别通过 Discovery、JWKS、PKCE S256、授权码、ID Token、refresh 轮换、UserInfo、introspection 和撤销；两者分别输出包含全部 10 项检查的 JSON 结果。 |
| R19 | 未覆盖 | 受本机无 Docker、无三城市网络环境、无实体 WebAuthn 安全密钥、无真实 AD 域与生产运行环境限制；需要在部署环境补充验收记录。 |

## 证据

以下命令在当前工作树执行并通过（Cargo 使用临时 `CARGO_TARGET_DIR`，不占用仓库所在磁盘）：

```text
cargo fmt --all -- --check
cargo fmt --manifest-path crates/store/Cargo.toml -- --check
cargo fmt --manifest-path crates/protocol/Cargo.toml -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo clippy --manifest-path crates/store/Cargo.toml --all-targets --all-features --locked -- -D warnings
cargo clippy --manifest-path crates/protocol/Cargo.toml --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --manifest-path crates/store/Cargo.toml --locked
cargo test --manifest-path crates/protocol/Cargo.toml --locked
bun run --cwd portal/web typecheck
bun run --cwd portal/web build
git diff --no-index portal/static portal/web/.output/public
git diff --check
```

一次性 PostgreSQL 16 实例上的契约测试均通过：

```text
cargo test --manifest-path crates/store/Cargo.toml --test postgres_contract --test session_revocation_contract --locked -- --ignored
cargo test -p adscope-core --test session_contract --locked -- --ignored
cargo test -p adscope-core --test oidc_contract --locked -- --ignored
```

其他核对结果：

- 3 个发布包 `adscope-core`、`adscope-portal`、`adscope-syncer` 验收时版本均为 `0.4.2`，与 Compose 镜像 tag 一致。
- `.github/workflows/release.yml` 与 2 份 `docker-compose.yml` 通过 Bun 1.4.5 YAML 解析；本机没有 Docker，未执行 `docker compose config` 或镜像构建。
- `portal/static` 与 `portal/web/.output/public` 均为 64 个文件，路径集合和 SHA-256 完全一致。
- `git diff --check` 无输出；`cargo fmt --check`、三套 Clippy 均退出码 0。
- 207 个工程源码与测试文件不超过 450 行；`deploy` 目录只有 `core`、`portal`、`syncer`。
- `employee_id` 不在当前源码、schema、部署配置或现行参考文档的实现语境中使用；历史 2026-10-21 文档保留原文。
- 真实 `adscope-core.exe` 以单个 PostgreSQL 16.16 数据库和只读根密钥文件启动成功：`GET /api/health` 返回 `200 {"status":"ok"}`；无工作负载凭据访问 `/.well-known/openid-configuration` 返回 `404`，携带本 issuer 凭据返回 `200` 且 `issuer=https://auth-a.example.com`，`/.well-known/jwks.json` 返回 1 个有效公钥；数据库包含 26 张表且只有 1 张 `audit_events`。

2026-12-21 补验的两套独立客户端结果：

```text
openid-client 6.9.1 (client_secret_basic):
discovery / jwks / pkce_s256 / authorization_code / id_token /
refresh_rotation / userinfo / introspection / revoke 通过

Authlib 1.9.12 (client_secret_post):
discovery / jwks / pkce_s256 / authorization_code / id_token /
refresh_rotation / userinfo / introspection / revoke 通过
```

2026-12-23 Back-Channel Logout 补验：

```text
cargo test -p adscope-core --lib backchannel_retry_delay --locked
cargo test -p adscope-core --test oidc_contract --locked -- --ignored
```

- 重试延迟序列固定为 `5, 10, 20, 40, 80, 160, 320, 640, 1280, 2560, 3600, 3600` 秒。
- 失败任务重试不新增 `backchannel.failed` 审计；恢复送达后写入 1 条 `backchannel.delivered` 审计。
- 第 11 次失败使用 3600 秒退避，不再停留在 320 秒。

## 差异说明

- 代码实现与自动化验证范围内的验收标准已满足；R19 环境验收尚缺真实三城市网络、Docker 构建运行、真实浏览器/安全密钥、真实 AD 和生产故障注入/并发，需要在对应环境完成后再将该项改为通过。
- 历史文档 `docs/specs/2026-10-21-core-portal-multi-issuer-design.md` 和 `docs/plans/2026-10-21-core-portal-multi-issuer-implementation.md` 是当时实现的历史记录，未改写其中的 `employee_id`；现行实现和现行文档不再使用该术语。
- 原记录中“Back-Channel Logout 需人工处理”的差异已消除：实现改为持续指数退避重试，设计状态轴同步为待发送、重试中、已送达，不引入人工处置接口。
