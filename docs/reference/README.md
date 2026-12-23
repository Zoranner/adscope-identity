# 参考文档

## 工程结构

```text
core                Core 中心服务：身份与目录、浏览器会话、OIDC 协议、管理 API、同步 API 与维护任务
portal              城市入口：TLS、静态页面、单一中心上游转发、同源校验
portal/web          Nuxt Web 源码
portal/static       Portal 镜像内置的静态构建产物
syncer              域内 Syncer、HTTP 客户端、本地 state 和域控写入
crates/issuer       共享 issuer 规范化与工作负载凭据注册
crates/protocol     跨进程契约：Syncer 同步协议与共享数据结构
crates/store        唯一 schema、身份与目录、会话、OIDC、审计仓储与单库事务
deploy/core         Core、PostgreSQL 与根密钥只读挂载模板
deploy/portal       单个城市 Portal 部署模板
deploy/syncer       Syncer MSI 安装说明
```

工程源码与测试文件（`*.rs`、`*.ts`、`*.vue`、`*.js`、`*.mjs`、`*.wxs`，排除构建产物、锁文件和 `portal/static`）单个按含空行总行数不超过 450 行；超过时按领域和职责拆分文件与子目录。

## 阅读顺序

- [系统架构](system-architecture.md)
- [OIDC 统一登录接入](oidc-integration.md)
- [数据模型](data-model.md)
- [API 契约](api-contract.md)
- [Syncer 同步协议](syncer-sync-protocol.md)
- [安全实现边界](security-boundary.md)

## 本地运行

Core、Portal 和 Syncer 是三个部署单元：Core 使用一个 PostgreSQL 数据库，并把会话、OIDC 与审计保存在同一个库中；Portal 只连接一个 `CENTER_URL`；Syncer 按 AD 域运行。环境变量模板位于 `deploy/core` 和 `deploy/portal`，其中 Core 启动时从当前目录读取 `.env`，Portal 读取进程环境变量：

```text
cp deploy/core/.env.example .env
```

OIDC 根密钥使用 `openssl rand -hex 32` 生成后写入权限受限的文件，并将 `OIDC_ROOT_KEY_FILE` 指向该文件；不要放进环境变量。按部署单元执行 `cargo run -p adscope-core` 与 `cargo run -p adscope-portal` 启动。

如需单独构建 Web：

```text
bun --cwd portal/web install --frozen-lockfile
bun run --cwd portal/web typecheck
bun run --cwd portal/web build
```

Portal 镜像托管 `portal/static` 的静态构建产物；修改前端后需要重新构建并同步 `portal/static`。普通用户入口为 `/login`，管理入口为 `/admin`。

Syncer 通过 MSI 安装并注册 Windows 服务；配置说明见 [部署指南](../guide/deployment.md)。

## 验证命令

Rust 代码修改后执行：

```text
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

根 workspace 排除 `crates/protocol` 和 `crates/store`，需要分别执行：

```text
cargo test --manifest-path crates/protocol/Cargo.toml
cargo clippy --manifest-path crates/protocol/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path crates/store/Cargo.toml
cargo clippy --manifest-path crates/store/Cargo.toml --all-targets --all-features -- -D warnings
```

PostgreSQL 集成测试（`--ignored`）需要 `ADSCOPE_TEST_POSTGRES_URL` 指向一次性 PostgreSQL 16 测试数据库：

```text
cargo test -p adscope-core --test session_contract -- --ignored
cargo test -p adscope-core --test oidc_contract -- --ignored
cargo test --manifest-path crates/store/Cargo.toml --test postgres_contract --test session_revocation_contract -- --ignored
```

Web 代码修改后执行：

```text
bun run --cwd portal/web typecheck
bun run --cwd portal/web build
```

文档修改至少检查链接、标题、接口路径和术语一致性；文档检查不代表真实 AD、TLS、密钥保护或生产权限已经验收。
