# Job Center Worker

The Worker is an MQ consumer and Executor supervisor. It does not embed CPython and does not connect to PostgreSQL. A stable `node_id`, tags, and named interpreter profiles define its scheduling capabilities.

Workers consume only `{prefix}.node.<node_id>.sync/async`. Commands and results use JSON-RPC 2.0. Executor IPC uses framed UDS on Unix and Named Pipes on NT. Started/final reports use persistent RabbitMQ queues with publisher confirms, so result reporting does not depend on Watchman or commander HTTP callbacks.

A hard execution timeout terminates the Unix process group or NT Job Object and recreates the Executor. stdout/stderr are diagnostic logs only.

## Interpreter profiles

`[interpreters.default]` is required. Each profile specifies a venv/uv-venv `home`, `pool_size`, and optional `executable`, `executor_binary`, and `requirements`. Worker sets `PYTHONEXECUTABLE`/`VIRTUAL_ENV` per child and clears `PYTHONHOME`; CPython discovers `pyvenv.cfg` during normal initialization.

One PyO3 binary supports the CPython ABI linked at build time. Use a separately built `executor_binary` for each distinct Python minor version.

```sh
uv venv .venv --python /usr/bin/python3
uv pip install --python .venv/bin/python -r script/requirements.lock
```

Python entry points are `run_task(params: dict) -> dict`. The shared importable libraries remain under `script/util/`.

## User business scripts

`script/business/` belongs to the node operator. It is not a submodule and does not require an external script repository. Git keeps only the empty directory through `.gitkeep`; all other files in it are ignored so repository updates do not track or replace user scripts. Shared libraries belong in `script/util/`, and public examples belong in `script/example/`.

To add a task, copy `script/template/business_script.py` to `script/business/my_task.py`, implement `main`, and submit the task with `script` set to `business.my_task`. The lock file covers shared dependencies only; operators install any additional dependencies into the appropriate interpreter profile.

Build and startup scripts copy the current `script/` tree to `dist/script/`, preserving the local `business/` directory in the deployment layout. Users remain responsible for their business files, versions, and extra dependencies.

## Direct CMDB client

`script/util/cmdb.py` calls `{CMDB_API_ROOT}/table/{query,new,update,delete}` directly with GET, POST, PATCH, and DELETE respectively; it no longer uses Watchman's legacy subsystem forwarding endpoint. Query filters are JSON-encoded into the `query` query parameter. The default API root is `http://127.0.0.1:9006/api`. Set `CMDB_API_ROOT` to the full API root when using a reverse proxy or another CMDB instance.

Authentication uses `WATCHMAN_JWT`, or `OP_USERNAME` plus `OP_PASSWD` injected by the service manager. There are no built-in account defaults or fixed user IDs. A 401 response triggers one login and retry only when credentials are available; the destination API remains responsible for validating every token. `WATCHMAN_API_ROOT` retains its path-prefix meaning, so set it to an empty string for direct local Watchman access. TLS verification is enabled by default; `CMDB_CA_BUNDLE` can select a private CA.

The existing `call(operation, table, param)` shape is preserved. Use `schema="cmdb_data"` for a discovered ordinary table, and `options={"limit":100,"offset":0,"order_by":"id","order":"asc"}` for query pagination. Managed dynamic models omit `schema`. Query responses return their record list directly in `data`; callers must check `code` before using it. Keep credentials out of scripts and source control.

## Runnable examples

`script/example/` includes these standard-library-only examples. They require no Watchman, CMDB, cloud account, or other external service and can run directly from the Web dispatch page:

| `script` | Example `params` | Purpose |
|---|---|---|
| `example.hello` | `{"name":"CLASP"}` | Parameter handling and structured results; `print` output goes to logs only |
| `example.environment_info` | `{}` | Inspect the node, CPython version, venv paths, and Executor PID |
| `example.number_stats` | `{"numbers":[1,2,3.5]}` | Array parameters, numeric calculations, and validation |
| `example.sleep` | `{"seconds":1}` | Async execution and `execution_timeout_ms` hard-timeout checks |

`example.number_stats` returns `code=400` for invalid parameters. `example.sleep` accepts 0–60 seconds; set the task's `execution_timeout_ms` below the sleep duration to verify timeout termination, with an expected failed task status.

Scripts use `/km/watchman` by default. `util.auth` normalizes authorization to `Bearer <token>`; see the direct CMDB client section for authentication and local direct-access settings.
