import os
import platform
import socket
import sys
from datetime import datetime, timezone


def run_task(params: dict) -> dict:
    return {
        "code": 200,
        "msg": "ok",
        "data": {
            "hostname": socket.gethostname(),
            "platform": platform.platform(),
            "python_version": platform.python_version(),
            "executable": sys.executable,
            "prefix": sys.prefix,
            "base_prefix": sys.base_prefix,
            "executor_pid": os.getpid(),
            "time_utc": datetime.now(timezone.utc).isoformat(),
        },
    }
