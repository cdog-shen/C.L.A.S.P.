# C.L.A.S.P. 更名与仓库整理报告

## 1. 结果概览

本次完成以下工作：

- 项目展示名统一为 **C.L.A.S.P.**，全称为 **Composable Logic Automation with Scriptable Plugins**。
- 9 个 Cargo workspace 成员全部迁移到 `crates/`。
- 工作区脚本、Docker、Compose、Nginx 与测试基础设施统一归入 `build/`，不再单设容器资源目录。
- GitHub/Gitea workflow 保留在平台要求的固定目录，并清理硬编码路径、无效演示流程和过时的依赖安装。
- 对照当前源码修正文档中的路由、鉴权、热重载、目录和部署说明。
- 全 workspace 格式检查、check、Clippy、release 构建及 6 个 `individual` 变体检查均通过。

本报告记录上述仓库整理时的验证结果，相关改动后续按模块提交。

## 2. 最终目录结构

```text
.
├── crates/                       # 全部 9 个 workspace crate
│   ├── share-lib/
│   ├── watchman/
│   ├── cmdb-diesel-orm/
│   ├── cmdb-sqlx-dyn/
│   ├── cloud-api/
│   ├── file-agent/
│   ├── jc-commander/
│   ├── jc-worker/
│   └── yell/
├── build/                        # 工程脚本、CI/CD 与部署资源
│   ├── *.sh                      # 工作区构建、检查与本地启动脚本
│   ├── docker/
│   │   ├── Dockerfile.builder
│   │   └── Dockerfile.runner
│   ├── nginx/
│   │   ├── clasp_api.conf        # 宿主机回环上游
│   │   └── clasp_api.docker.conf # Compose 服务名上游
│   ├── test-infra/
│   │   ├── compose.yaml
│   │   └── initdb/
│   ├── compose.yaml              # 业务构建与运行
│   └── README.md                 # build/ 目录和使用说明
├── doc/                          # 规范、设计、API 与历史分析
├── .github/workflows/check.yml   # GitHub 检查门禁
├── .gitea/workflows/build.yaml   # Gitea 构建流程
├── Cargo.toml
├── Cargo.lock
└── CLASP_REORGANIZATION_REPORT.md  # 本报告
```

`target/` 继续只承载 Cargo 构建产物；`dist/` 统一承载 release 服务二进制以及容器运行所需配置和日志目录。

## 3. 更名范围

### 已更新

- 根目录中英文 README：加入新名称、全称、架构说明、组件索引和新命令。
- `AGENTS.md`：项目名、`crates/` 布局、CI/CD 目录、Compose 命令和新增 crate 登记规则。
- `share-lib`、`watchman`、`yell` 的中英文 crate README。
- 编码、骨架、命名、注释、日志、错误处理等中英文规范中的项目名与源码路径。
- Docker 镜像、容器工作目录、测试容器/网络/卷及 workflow 的展示名称。
- 删除了 watchman 中文 README 中指向个人电脑绝对路径的过期注释。

### 有意保留的兼容标识

- Cargo crate 名和二进制名不变，例如 `watchman`、`cmdb-diesel-orm`。
- 外部 HTTP 路径不变，包括现有 `/km/...` Nginx 前缀和 `/api/subsystem_call/...` 旧链路。
- 数据表、数据库、model 子目录和配置键不做重命名，避免引入接口或数据库迁移变更。
- `jc-worker` 脚本中的旧调用 URL 不改写。

当前本地检出目录名和远端仓库 URL 属于托管环境设置，本次未修改目录本身或远端配置。

## 4. crate 迁移与引用修复

迁移后的成员为：

- `crates/share-lib`
- `crates/watchman`
- `crates/cmdb-diesel-orm`
- `crates/cmdb-sqlx-dyn`
- `crates/cloud-api`
- `crates/file-agent`
- `crates/jc-commander`
- `crates/jc-worker`
- `crates/yell`

同步修复：

- 根 `Cargo.toml` 的 `members` 和 `share-lib` path 依赖。
- `build/` 下 crate 目录检查及配置模板复制路径。
- `.gitignore` 中 watchman 与 jc-commander 的本地配置路径。
- watchman 的 Diesel migration 命令。
- 规范文档、OpenAPI 注释及 README 中所有旧 crate 根相对路径。
- `crates/jc-worker/script/business` 的 gitlink 通过 `git mv -f` 单独登记，避免新位置被忽略规则跳过。

`Cargo.lock` 无需因纯目录迁移修改。

## 5. CI/CD 整理

### 文件归位

| 原位置 | 新位置 |
| --- | --- |
| `Dockerfile.builder` | `build/docker/Dockerfile.builder` |
| `Dockerfile.runner` | `build/docker/Dockerfile.runner` |
| `docker-compose.yaml` | `build/compose.yaml` |
| `docker-compose.test-infra.yaml` | `build/test-infra/compose.yaml` |
| `build/test-infra/initdb/` | `build/test-infra/initdb/` |
| `build/km_nginx_proxy.conf` | `build/nginx/clasp_api.docker.conf` |
| `build/clasp_api.conf` | `build/nginx/clasp_api.conf` |

原有的未跟踪测试基础设施和 `clasp_api.conf` 均已保留并纳入新布局。

### GitHub Actions

`.github/workflows/check.yml` 继续在 push 和 pull request 时执行：

- `cargo fmt --all -- --check`
- `cargo check --workspace`

移除与当前 `pq-sys = bundled_without_openssl` 决策不一致的 `libssl-dev` 安装，保留基本编译工具。

### Gitea Actions

`.gitea/workflows/build.yaml` 调整为：

1. 使用 `actions/checkout@v4` 检出代码。
2. 执行格式检查。
3. 执行 `cargo clippy --workspace --all-targets`。
4. 执行 `cargo build --release --workspace`。
5. 保留原有 Bark 开始/结果通知。

移除了 runner 上的固定 `~/kmws/kernel_master_ws` 路径、手工 `git pull` 和逐目录 `cargo clean` 构建。无项目用途的 `.gitea/workflows/demo.yaml` 已删除。

GitHub/Gitea 不会从任意 `build/` 子目录发现 workflow，因此这两个平台的 workflow 仍保存在各自固定目录。

## 6. 构建与运行链路修复

- `build/start_all_by_docker_compose.sh` 改用 Docker Compose 插件命令，并补齐 `file-agent`、`yell` 的配置模板复制。
- 运行目录由 `target/` 统一修正为 `dist/`，与 `build/build_all_ws.sh` 的二进制输出位置一致。
- Compose 项目名设为 `clasp`，builder 工作目录改为 `/root/clasp`，默认网络相应为 `clasp_default`。
- Compose 的 build context、Dockerfile、运行卷和 Nginx 挂载均改为新布局下的相对路径。
- 构建、检查、Clippy、格式化和启动脚本增加 `set -e`，不再因末尾固定 `exit 0` 而掩盖失败。
- 补齐 `build/*.sh` 的可执行位，使文档中的直接调用方式有效。
- 测试资源改为 `clasp-test-*` 命名。若机器上已有旧 `kernel-master-test-*` 数据卷，本次不会自动迁移或删除它们；本次也未启动测试容器。

## 7. 文档 catch-up 结果

除路径和品牌替换外，对照源码完成了以下实质性修正：

- watchman 旧转发路径修正为实际的 `POST /api/subsystem_call/{subsystem_name}`，不再包含已不存在的 `{operate}` 段。
- 明确 DB/LDAP 双认证及“LDAP 只验密、本地 JWT/RBAC 不变”的当前行为。
- `/api/auth/verify` 的说明更新为当前 `/api` → `/auth` scope 注册方式：Bearer JWT 经 `JwtAuth`，`PermissionCheck` 跳过端点自身权限判定，handler 校验子系统并检查目标 path/method。
- `/api/reload` 当前由 watchman 和 cmdb-sqlx-dyn 注册，不再写成“仅 watchman”。
- `/api/hey` 的 GET+POST 支持范围补上 cmdb-sqlx-dyn。
- `UserAuthConfig` 构造位置补充 yell 使用 `config/app.rs` 的实际情况。
- 新 crate 接入清单改为在 `crates/<name>` 创建并登记到 `build/compose.yaml`。
- `doc/analysis.md` 增加历史快照声明，避免把旧行号和旧问题误认为当前状态。
- `doc/todo.md` 中 Compose 路径和 GitHub runner 依赖说明同步到当前实现。

## 8. 验证结果

以下命令均已在最终目录布局上实际执行并通过：

```sh
cargo metadata --no-deps --format-version 1
build/fmt_all_ws.sh -- --check
build/check_all_ws.sh
build/clippy_all_ws.sh
build/build_all_ws.sh
```

6 个独立运行变体也逐一通过：

```sh
cargo check -p cmdb-diesel-orm --features individual
cargo check -p cmdb-sqlx-dyn --features individual
cargo check -p cloud-api --features individual
cargo check -p jc-commander --features individual
cargo check -p yell --features individual
cargo check -p file-agent --features individual
```

其他检查：

- 所有 `build/*.sh` 均通过 `sh -n`。
- `docker compose -f build/compose.yaml config --quiet` 通过。
- `docker compose -f build/test-infra/compose.yaml config --quiet` 通过。
- 8 个 release 服务二进制均存在且可执行于 `dist/`。
- 37 个 Markdown 文件的本地链接检查通过。
- 旧项目名、旧工作区路径、旧 crate 根路径和旧 Compose/Nginx 路径扫描无残留（本报告中的历史说明除外）。
- `git diff --check` 通过。
- 未留下临时验证脚本、日志或测试报告文件。

### 既有警告

检查与构建成功，但源码仍有既有警告，主要包括：

- yell 的两个未使用 `get_by_id`。
- 多个 crate 的未使用 `diesel_migrations`，以及 watchman/yell 的 `bcrypt` 警告。
- 既有的 Clippy 风格建议，如多余引用、`ptr_arg`、`new_ret_no_self` 等。

当前项目未开启 `-D warnings`，这些警告未作为本次更名和目录迁移的一部分处理。

## 9. 未执行的验证与后续注意事项

- 未实际触发 GitHub/Gitea 远端 workflow。
- 本机没有可用的 Python、Node、Ruby 或 Perl YAML 解析库，因此未额外做 workflow 的第三方 YAML 解析；Compose 文件已由 Docker 实际解析通过。
- 未构建或启动 Docker 业务容器，未连接 PostgreSQL、RabbitMQ、LDAP，也未执行数据库迁移或服务级集成测试。
- 未启动测试基础设施，因此没有创建新的 `clasp-test-*` 容器或数据卷。
- 启动脚本会覆盖 `dist/` 中的同名配置，实际部署前需先调整 `crates/` 中的模板或备份自定义配置。
- 若需重命名远端仓库、当前检出目录、外部 `/km/` API 前缀或数据库对象，应作为单独的兼容性变更处理。
