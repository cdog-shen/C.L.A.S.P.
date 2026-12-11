# Job Center Executor

`jc-executor` 是由 Worker 监督的常驻 Rust 进程，通过 PyO3 内嵌一个 CPython 主解释器。它不连接 MQ/DB，也不提供 HTTP。

Worker 传入 IPC endpoint、generation、解释器名和 script_root。Executor 正常初始化 CPython，验证 `sys.executable/prefix/base_prefix`、venv site-packages 和共享 `util` 导入，然后发送 `executor.ready`。请求循环支持 `task.execute`、`executor.ping` 和 `executor.shutdown`。

每个进程一次只执行一个脚本。脚本通过 `run_task(dict)` 返回 code/msg/data；Python 异常、业务失败和协议错误具有不同结果语义。stdout/stderr 不参与结果协议。

Unix IPC 为 UDS，NT 为 Named Pipe，均为 u32 大端长度前缀 + JSON-RPC 2.0。硬超时由 Worker 终止整个进程边界处理。

构建时通过 `PYO3_PYTHON` 选择解释器；运行期通过子进程的 `PYTHONEXECUTABLE`/`VIRTUAL_ENV` 自动发现 uv venv。跨 CPython minor version 必须重新构建对应 Executor 二进制。
