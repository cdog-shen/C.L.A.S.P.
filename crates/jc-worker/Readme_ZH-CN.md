# Job Center Worker

Worker 是稳定节点上的 MQ 消费者和 Executor 监督器，不直接加载 Python，也不直接连接 PostgreSQL。每个节点使用固定 `node_id`、标签和一组命名解释器参与 commander 调度。

## 执行链路

1. 通过 `node.register` / `node.heartbeat` 向 commander 上报平台、标签、解释器版本和容量。
2. 只消费 `{prefix}.node.<node_id>.sync/async` 队列。
3. 按请求的 interpreter 选择常驻 `jc-executor` 进程池。
4. Unix 使用 UDS，NT 使用 Named Pipe；消息为长度分帧的 JSON-RPC 2.0。
5. started/final 通过持久化 report exchange 返回 commander，publisher confirm 成功后才 ack 任务，不经过 Watchman 或 commander HTTP 回写。
6. 执行硬超时时，Unix 终止进程组，NT 终止 Job Object，并重建 Executor。

脚本保留在 `script/`，入口为 `run_task(params: dict) -> dict`。stdout/stderr 只用于日志，结构化结果通过 IPC 返回。既支持下划线历史名（`test_print`），也支持点号模块路径（`example.business_LightHouseCheck` → `script/example/business_LightHouseCheck.py`）。

## 用户业务脚本

`script/business/` 是用户自有业务脚本目录，不是 submodule，也不需要关联外部脚本仓库。Git 只通过 `.gitkeep` 保留空目录，目录中的其他文件均由 `.gitignore` 排除，仓库不会跟踪或更新用户的业务脚本。公共代码放在 `script/util/`，公共示例放在 `script/example/`，不要写入该目录。

新增任务时，将 `script/template/business_script.py` 复制为 `script/business/my_task.py`，实现其中的 `main`，并把任务 `script` 设置为 `business.my_task`。`script/requirements.lock` 只锁定公共依赖，用户脚本增加的第三方依赖由节点运维人员安装到对应解释器环境。

构建和启动脚本会按 `script/` 的当前内容复制到 `dist/script/`，因此本地 `business/` 会随部署目录保留；业务文件及其版本管理由用户自行负责。

## 配置

```toml
[server_config]
node_id = "7f0d6c7a-0000-4000-8000-000000000001"
tags = ["unix", "lighthouse"]
script_dir = "script"
executor_path = "./jc-executor"
runtime_dir = "runtime/jc"
heartbeat_interval_ms = 5000

[mq_config]
mq_str = "amqp://commander:commander@127.0.0.1/job_center"
queue_prefix = "job_center"

[interpreters.default]
home = ".venv"
pool_size = 2
requirements = "script/requirements.lock"
```

`[interpreters.default]` 必须存在。`home` 支持标准 venv 和 uv venv；Unix 默认使用 `bin/python`，NT 默认使用 `Scripts/python.exe`，可用 `executable` 覆盖。

Worker 为每个 Executor 子进程设置 `PYTHONEXECUTABLE` 和 `VIRTUAL_ENV`，清除 `PYTHONHOME`。CPython 根据可执行文件路径自动发现 `pyvenv.cfg` 和 site-packages；不启动 venv 的 python 进程，也不手工拼接 prefix。

同一 PyO3 二进制只能使用其构建时链接的 CPython ABI。不同 minor version 必须分别构建，并通过 `executor_binary` 指定，例如：

```toml
[interpreters.py314]
home = 'C:\pyenv\py314'
pool_size = 1
executor_binary = './jc-executor-py314.exe'
```

## 环境准备

```sh
uv venv .venv --python /usr/bin/python3
uv pip install --python .venv/bin/python -r script/requirements.lock
```

不同解释器环境分别安装兼容依赖。运行时不自动执行 pip/uv，也不自动执行数据库迁移。

脚本默认通过 `/km/watchman` 访问 Watchman；直连 Watchman 时，在 Worker 环境变量中设置 `WATCHMAN_API_ROOT=""`，使登录路径变为 `/api/auth/login`、`/api/auth/me/{uid}`。Bearer scheme 统一按 `Bearer <token>` 发送。

## 检查

```sh
cargo check -p jc-worker
cargo test -p jc-worker --test interpreter_config
```

真实进程树终止、MQ 持久化和多节点路由仍需在对应 Unix/NT 环境做集成验收。
