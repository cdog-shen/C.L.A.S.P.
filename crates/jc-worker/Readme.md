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

Scripts use `/km/watchman` by default. Set `WATCHMAN_API_ROOT=""` for direct Watchman access, producing `/api/auth/login` and `/api/auth/me/{uid}`. Authorization is normalized to `Bearer <token>`.
