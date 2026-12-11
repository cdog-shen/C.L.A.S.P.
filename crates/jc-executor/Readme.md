# Job Center Executor

A Worker-supervised Rust process embedding one CPython interpreter through PyO3. It has no MQ, DB, or HTTP dependencies.

Worker supplies the IPC endpoint, generation, interpreter profile, and script root. Executor validates CPython prefixes, venv site-packages, and shared imports before announcing ready. It handles framed JSON-RPC 2.0 `task.execute`, ping, and shutdown requests over UDS (Unix) or Named Pipe (NT).

Scripts return `{code, msg, data}` from `run_task(dict)`. Business failures, Python exceptions, and protocol failures remain distinct; stdout/stderr are logs only. Worker owns hard process-tree termination.

`PYO3_PYTHON` selects the build ABI. Runtime `PYTHONEXECUTABLE`/`VIRTUAL_ENV` enable standard venv/uv-venv discovery. Build a separate Executor binary for each CPython minor version.
